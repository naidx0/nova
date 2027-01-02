//! Exhaustive dispatch is the gate. A new leaf in the model, the keys or the phone
//! has to land on an actual input before this program will compile again.
use crate::{
    Result,
    catalog::Verb,
    finger, guest, issue, order,
    play::{Step, make},
    storefront::Shop,
    tab,
    wire::{Receipt, Wire},
    world::{GUEST, PHONE, Player, World},
};
use nova_desk::{KEYS, Need, View};
use nova_model::{
    Act, ActId, AskId, AskMoments, BatchId, Browser, CallerId, DecisionId, Do, DoAccount, DoBatch, DoControl, DoDoor,
    DoDraft, DoWaiting, DraftId, Get, HostId, How, ItemId, Kind, Lent, LentId, Memory, MemoryId, MomentId, NoCode,
    OutOf, PageAnswer, PersonId, RoutineId, RuleId, RunId, ServerId, SignOut, Soon, Sorted, SortedBy, ThingId, Up, Use,
    Want, Yours,
    brain::{self, AskBrain, DoFeed, DoTalk, Look},
    changes::{AskChanges, DoChanges, Next, Span, What},
    health::Part,
    rooms::{DoRoom, May, See, Share},
    routines::DoRoutine,
    servers::{self, AskServer, DoServer},
    terminal::{Size, Spot, TerminalUp},
    tools::{Deed, PartKind, Shape, When},
    waiting::Words,
    wrote::{Begins, DoLetter, Says},
};
use rand::{RngExt, SeedableRng, rngs::SmallRng};
use serde_json::json;
use uuid::Uuid;

fn fine() -> nova_model::Pick {
    nova_model::Pick { agent: "pretend".into(), model: Some("fine".into()), effort: None }
}

pub fn deck(seed: u64, shift: usize) -> Vec<Step> {
    use Verb::*;
    let mut rng = SmallRng::seed_from_u64(seed ^ (shift as u64).rotate_left(32));
    order::route(Verb::ALL, seed, shift)
        .into_iter()
        .enumerate()
        .map(|(index, verb)| {
            let (who, home) = match verb {
                PhoneNew | PhoneOpen | PhoneEdit | PhonePut | PhoneDraft | PhoneRecover | PhoneSend | PhoneSteer
                | PhoneChoose | PhonePicks | PhoneAside | PhoneStop | PhonePlan | PhoneOlder | PhoneRoutine
                | PhonePause | PhoneName | PhoneFold | PhoneMore | PhonePin | PhoneRename | PhoneGroup
                | PhoneSettle | PhoneUnfold | PhoneAgain | PhoneTakeBack | PhoneNow | PhoneModels
                | PhoneOlderModels | PhoneModel | PhoneEffort | PhoneForNew | PhoneProject | PhoneComputer
                | PhoneStopCall | PhonePrints | PhoneGoesOn | PhoneStays | PhoneLook | PhoneLetter
                | PhoneOlderLetters | InboxTurn | InboxPress | InboxReply | InboxTicked | InboxUndo | InboxHalt
                | InboxSent | InboxOlder | InboxSettled => (PHONE, 0),
                RoomName | PhoneRead | PhoneLeave => (GUEST, 0),
                // The new account on the first host must not be needed for a switch on the second.
                AccountUse => (2, 1),
                Say => (if rng.random_bool(0.5) { 1 } else { GUEST }, 0),
                MakeWorkspace | RenameWorkspace | CloseWorkspace | Make | Rename | Move | Went | Settle | Remember => {
                    (rng.random_range(0..3), rng.random_range(0..3))
                }
                _ => (2, 0),
            };
            Step { index, who, home, verb }
        })
        .collect()
}

/// A finger lands on what it sees: the talk is open on the phone first. On a bad day it may not come.
pub async fn sees(world: &mut World, store: &Shop, step: Step) -> Result<()> {
    use Verb::*;
    let old = matches!(
        step.verb,
        PhoneUnfold
            | PhoneAgain
            | PhoneTakeBack
            | PhoneNow
            | PhoneStopCall
            | PhonePrints
            | PhoneGoesOn
            | PhoneStays
            | PhoneLook
            | PhoneLetter
            | PhoneOlderLetters
    );
    if let Some(t) = store.ready[&step.index].thread.filter(|_| old) {
        world.players[PHONE].desk.go(View::Thing(t));
        world.players[PHONE].flush("")?;
        _ = world.prepare(2_000, "the talk did not come", |w| w.players[PHONE].desk.around(t).loaded).await;
    }
    Ok(())
}

pub fn press(world: &mut World, store: &Shop, wire: &mut Wire, step: Step) -> Result<Receipt> {
    use Verb::*;
    let Step { index, who, home, verb } = step;
    let slot = &store.ready[&index];
    let work = world.work[home];
    let thing = store.shared;
    let name = format!("Order {index}");
    let number = index as u64 + 1;
    let actor = &mut world.players[slot.phone.unwrap_or(who)];
    let desk = &mut actor.desk;
    let before = actor.presses.len();
    let act = |act| Up::Do(Do { id: ActId::new(), act });
    let get = |get| Up::Get { id: number, get };
    let tool = |want| get(Get::Use(Use { proof: String::new(), id: Uuid::now_v7(), want }));
    let look = |ask| get(Get::Changes(ask));
    let change = |it| act(Act::Changes(it));
    let room = |it| act(Act::Room(it));
    let put = |what| room(DoRoom::Share { thing, id: ItemId::new(), what });
    let terminal = |up| Up::Terminal { thing: store.terminal, up };
    let size = Size { cols: 60, rows: 8 };
    #[expect(clippy::unwrap_or_default, reason = "the default is an empty id, not a new one")]
    let run = wire.run.unwrap_or_else(RunId::new);
    let thread = || slot.thread.expect("a thread for this press");
    let item = || slot.item.expect("a message for this press");
    let ask = || slot.ask.expect("a question for this press");
    let decision = || slot.decision.expect("a decision for this press");
    let routine = || slot.routine.expect("a routine for this press");
    // A withdrawn subject has no folder, remote or changes. Nothing can be published.
    let gone = ThingId::new();
    let what = What { path: "hours.txt".into(), ..What::default() };
    let expired = String::from("old");
    let missing = Some(NoCode::Missing);
    let invalid = Some(NoCode::Invalid);
    let late = Some(NoCode::Late);
    let ended = Some(NoCode::Forbidden);
    let mut send = |up, no| wire.send(verb, up, no);
    match verb {
        LinkHello => return wire.hello(world),
        LinkWatch => return send(Up::Watch { since: None }, None),
        LinkOpen => return send(Up::Open { thing, since: None, last: 30 }, None),
        LinkClose => return send(Up::Close { thing }, None),
        LinkPages => return send(Up::Pages(vec![work.page]), None),
        LinkKeeps => return send(Up::Keeps(vec![work.page]), None),
        LinkLent => {
            return send(
                Up::Lent(vec![Lent {
                    id: LentId::new(),
                    to: thing,
                    name,
                    program: "Till".into(),
                    tab: false,
                    whole: false,
                    needs: None,
                }]),
                None,
            );
        }
        LinkBusy => return send(Up::Busy(true), None),
        LinkOffers => return send(Up::Offers(true), None),
        // As it is already: this window wants all of it.
        LinkPrints => return send(Up::Prints(true), None),
        // Nobody asked this window for it, so nothing comes of it.
        LinkNewest => return send(Up::Newest(nova_model::HowNew::Newest), None),
        // Nobody sends the message for which this one gets ready.
        LinkSoon => {
            let pick = fine();
            return send(Up::Soon(Some(Soon { thing: ThingId::new(), workspace: work.project, pick })), None);
        }
        LinkUses => {
            let used = nova_model::Uses { window: Uuid::now_v7(), things: vec![(thing, 0)], only_here: vec![] };
            return send(Up::Uses(used), None);
        }
        LinkRests => return send(Up::Rests(vec![work.page]), None),
        LinkYours => return send(Up::Yours(vec![Yours { page: work.page, by: work.thread, turn: None }]), None),
        LinkPaged => {
            return send(
                Up::Paged {
                    id: Uuid::now_v7(),
                    answer: PageAnswer { ok: true, text: name, pictures: vec![], ..Default::default() },
                },
                None,
            );
        }
        MakeWorkspace => {
            desk.make_project(home, &name, None);
        }
        RenameWorkspace => desk.rename_project(work.project, &name),
        CloseWorkspace => desk.close_project(work.other, true),
        Make => {
            make(desk, work.project, Kind::Thread { pick: None }, &name);
        }
        Rename => desk.rename(work.thread, &name),
        Group => desk.put_in_group(thread(), Some(&name)),
        Nick => desk.call(home, &format!("N{}", index % 1000)),
        // With one panel there is nothing to put before another, and an order can always be another one.
        Panels => {
            let now = desk.sorted().map_or(SortedBy::Used, |it| it.by);
            desk.sort_panels(if now == SortedBy::Name { SortedBy::Newest } else { SortedBy::Name });
        }
        Face => desk.look_like(if index % 2 == 0 { "coral" } else { "blue" }, "round"),
        Tidy => desk.settle_after(if index % 2 == 0 { 24 } else { 0 }),
        Board => desk.show_as_board(index % 2 == 0),
        // With one head there is nothing to put before another.
        Heads => {
            let id = desk.own_novas().find(|it| it.0 == home).expect("its computer").1.id;
            let heads = Sorted { by: SortedBy::Hand, hand: vec![name], at: i64::from(index as u32), rev: 0 };
            return send(act(Act::Heads { id, heads }), None);
        }
        Names => desk.name_or_not(),
        Renews => desk.renew_or_not(),
        // Off, the session would stay that `PhoneStays` has to stay.
        Resumes => {
            let id = desk.own_novas().find(|it| it.0 == home).expect("its computer").1.id;
            return send(act(Act::Resumes { id, on: true }), None);
        }
        Browses => desk.browse_with(if index % 2 == 0 { Browser::Ask } else { Browser::Nova }),
        // At the time that `Rights` has, too: the clocks of these windows are hours apart, and the later choice counts.
        AgentMay => {
            let id = desk.own_novas().find(|it| it.0 == home).expect("its computer").1.id;
            let rights = (index % 2 == 0).then_some(nova_model::Rights::All);
            return send(act(Act::AgentMay { id, agent: "pretend".into(), rights }), None);
        }
        NameAnew => return send(act(Act::NameAnew { id: gone }), missing),
        AccountNew => desk.do_account(home, DoAccount::New { agent: "pretend".into(), account: "2".into() }),
        AccountName => desk.do_account(home, DoAccount::Name { agent: "pretend".into(), account: String::new(), name }),
        AccountUse => desk.do_account(home, DoAccount::Use { agent: "pretend".into(), account: "2".into() }),
        AccountThen => desk.do_account(home, DoAccount::Then { agent: "pretend".into(), to: None }),
        AccountRemove => {
            let one = DoAccount::Remove { agent: "pretend".into(), account: "9".into() };
            return send(act(Act::Account(one)), missing);
        }
        // Of an agent that nobody here has: there is no account to sign out of.
        AccountSignsOut => {
            let one = DoAccount::SignsOut { agent: "nobody".into() };
            return send(act(Act::Account(one)), missing);
        }
        // Only at that computer itself can one open it or give more. This link is of another device.
        DoorOpen => return send(act(Act::Door(DoDoor::Open(true))), ended),
        DoorLet => {
            let it = DoDoor::Let { id: CallerId::new(), may: nova_model::Rights::Asks };
            return send(act(Act::Door(it)), ended);
        }
        DoorNo => return send(act(Act::Door(DoDoor::No { id: CallerId::new() })), missing),
        DoorMay => {
            let it = DoDoor::May { id: CallerId::new(), may: nova_model::Rights::Asks };
            return send(act(Act::Door(it)), ended);
        }
        DoorEnd => return send(act(Act::Door(DoDoor::End { id: CallerId::new() })), missing),
        Pin => desk.pin(thread(), true),
        Pick => return send(act(Act::Pick { id: work.thread, pick: fine() }), None),
        Switch => return send(act(Act::Switch { thing: work.thread, pick: fine() }), None),
        Move => desk.move_to(work.thread, work.other),
        Went => desk.went(work.page, &format!("https://example.invalid/{index}"), &name),
        Settle => desk.settle(work.thread, true),
        Delete => desk.delete(thread()),
        Seen => return send(act(Act::Seen { id: work.thread }), None),
        Unseen => return send(act(Act::Unseen { id: work.thread }), None),
        With => return send(act(Act::With { id: work.page, to: Some(work.thread) }), None),
        Say => {
            desk.go(View::Thing(thing));
            desk.typed(thing, &step.words());
            desk.send(thing, Some(How::Next));
        }
        TakeBack => desk.take_back(thread(), item()),
        SendAgain => desk.send_again(thread(), item()),
        SendAgainWith => {
            desk.pick(thread(), fine());
            desk.send_again(thread(), item());
        }
        SendNow => desk.send_now(thread(), item()),
        // Nobody holds it yet, it did not go away, and it is not joined with itself.
        WaitingHold | WaitingKeep | WaitingLetGo | WaitingTooLate | WaitingOrder | WaitingJoin | WaitingBack => {
            let (item, by, words) = (item(), Uuid::now_v7(), Words { text: "say Changed".into(), ..Words::default() });
            let (does, no) = match verb {
                WaitingHold => (DoWaiting::Hold { item, by, draft: words }, None),
                WaitingKeep => (DoWaiting::Keep { item, by, words }, late),
                WaitingLetGo => (DoWaiting::LetGo { item, by }, late),
                WaitingTooLate => (DoWaiting::TooLate { item, goes: true }, late),
                WaitingOrder => (DoWaiting::Order { items: vec![item] }, None),
                WaitingJoin => (DoWaiting::Join { item, with: item }, late),
                _ => (DoWaiting::Back { item }, late),
            };
            return send(act(Act::Waiting { thing: thread(), does }), no);
        }
        Stop => desk.stop(thread()),
        // No session sent it, so nobody goes on with its work.
        GoOn => return send(act(Act::GoOn { thing: work.thread, new: ThingId::new(), on: None }), invalid),
        // There is no such session, and that one was forked from nothing.
        Fork => return send(act(Act::Fork { id: ThingId::new(), from: gone }), missing),
        InCopy => return send(act(Act::InCopy { thing: work.thread, on: false }), invalid),
        // It goes nowhere, so there is nothing to call back.
        GoElsewhere => {
            return send(act(Act::GoElsewhere { thing: work.thread, new: ThingId::new(), on: None }), late);
        }
        BatchStop | BatchPutAway | BatchBringBack => {
            let does = match verb {
                BatchStop => DoBatch::Stop,
                BatchPutAway => DoBatch::PutAway,
                _ => DoBatch::BringBack,
            };
            return send(
                act(Act::Batch {
                    batch: BatchId::new(),
                    things: vec![thing],
                    does,
                    at: None,
                    tasks: vec![],
                    with: vec![],
                }),
                missing,
            );
        }
        // It waits for no room.
        StartNow => return send(act(Act::StartNow { thing: work.thread, at: None }), late),
        StopCall => desk.stop_call(thread(), item()),
        // Nothing runs there that did not stop.
        End => return send(act(Act::End { thing: work.thread }), late),
        // Nothing goes on there without a turn.
        Job => {
            return send(
                act(Act::Job { thing: work.thread, job: nova_model::JobId::new(), on: false, since: None }),
                late,
            );
        }
        KeepJob => return send(act(Act::KeepJob { thing: work.thread, job: nova_model::JobId::new() }), late),
        // It works in the project itself, so there is nothing to take over.
        Copy => return send(act(Act::Copy { thing: work.thread, take: true }), late),
        // Nobody gave this thread a goal, so there is no question about its check.
        Goal => {
            let goal = Act::Goal { ask: AskId::new(), command: "true".into(), turns: 1, share: 1 };
            return send(act(goal), late);
        }
        Shorten => desk.shorten(thread()),
        Disallow => desk.disallow(work.thread),
        Answer => desk.answer(thread(), ask(), nova_model::Answer::Picked(vec![1])),
        Later => desk.put_off(thread(), Some(desk.later().0)),
        Decide => desk.decide(decision().0, 1),
        Undo => return send(act(Act::Undo { decision: DecisionId::new() }), missing),
        Remember => {
            desk.remember(home, &name, None);
        }
        Recall => {
            let it = Memory::new(MemoryId::new(), name, None, None, desk.now());
            desk.recall(home, it);
        }
        ControlLater => {
            let later = DoControl::Later { decision: DecisionId::new(), until: None };
            return send(act(Act::Control(later)), missing);
        }
        ControlCheck => return send(act(Act::Control(DoControl::Check { decision: DecisionId::new() })), missing),
        ControlLookIn => {
            let look = DoControl::LookIn { decision: DecisionId::new(), workspace: work.project };
            return send(act(Act::Control(look)), missing);
        }
        Forget => desk.forget_memory(slot.note.expect("note")),
        TakeBackMoment => {
            let act = act(Act::TakeBackMoment { moment: MomentId::new(), line: None, again: false });
            return send(act, missing);
        }
        // What another computer of the person knows since long ago, said again after a reconnect.
        Know => {
            let it = Memory::new(MemoryId::new(), "The shop is shut on Mondays".into(), None, None, 1);
            return send(act(Act::Know(Box::new(it))), None);
        }
        // What the person signed out of on a computer that is off.
        SignOuts => {
            let it = SignOut { of: OutOf::All, on: HostId::new(), at: 1, stays: false, done: false };
            return send(act(Act::SignOuts(vec![it])), None);
        }
        Unknown => return send(act(Act::Unknown(json!({"future_change":{}}))), invalid),
        GetOlder => return send(get(Get::Older { thing, before: 20, count: 5, light: false }), None),
        GetFind => return send(get(Get::Find { text: "Stock".into(), count: 10 }), None),
        GetAgents => return send(get(Get::Agents), None),
        GetPlans => return send(get(Get::Plans), None),
        GetRenew => return send(get(Get::Renew("pretend".into())), None),
        GetPaces => return send(get(Get::Paces), None),
        GetRunning => return send(get(Get::Running), None),
        GetHolds => return send(get(Get::Holds), None),
        GetBring => {
            let (id, name, piece) = (Uuid::now_v7(), "stock.txt".into(), "VGVhIDI=".into());
            return send(get(Get::Bring { id, name, at: 0, piece, last: true }), None);
        }
        GetSpent => return send(get(Get::Spent { since: 0 }), None),
        GetLogged => return send(get(Get::Logged { since: 0 }), None),
        GetTakes => return send(get(Get::Takes { disk: false }), None),
        GetHeld => return send(get(Get::Held), None),
        GetLibrary => return send(get(Get::Library), None),
        GetMade => return send(get(Get::Made("bread".into())), None),
        GetMadeSince => return send(get(Get::MadeSince(0)), None),
        GetShelve => {
            let on = nova_model::HostId::new();
            return send(get(Get::Shelve { on, name: "Studio".into(), pieces: vec![] }), None);
        }
        MailLook | MailTalk | MailWhole | MailPlace | MailCopy | MailTells | MailMoved | MailBack | MailUndo
        | MailFacts | MailForget | MailTold | MailUnlearn | MailGiven | MailWorth | MailReads | MailNow | MailToNew
        | MailToSeen | MailToDone | MailToLater | MailToTopic | MailFromMessages | MailFromOn | MailFromAgents
        | MailFromAsks | MailNames => {
            // Of what is not there nothing is done, and nobody is told that it went wrong.
            let to = |does| AskBrain::Do { talks: vec![1], does, how: brain::How::default() };
            let from = |key: &str, does| AskBrain::Feed { key: key.into(), does };
            let ask = match verb {
                MailLook => AskBrain::Look(Look { words: "bread".into(), count: 9, ..Look::default() }),
                MailTalk => AskBrain::Talk(1),
                MailWhole => AskBrain::Whole(1),
                MailPlace => AskBrain::Place(1),
                MailCopy => AskBrain::Copy { had: 0 },
                MailTells => AskBrain::Tells { on: nova_model::HostId::new(), idle: 0, front: false },
                MailMoved => AskBrain::Moved { since: 0, back: 0 },
                MailBack => AskBrain::Back(Uuid::from_u128(1)),
                MailUndo => AskBrain::Undo(1),
                MailFacts => AskBrain::Facts,
                MailForget => AskBrain::Forget(1),
                MailTold => AskBrain::Told(1),
                MailUnlearn => AskBrain::Unlearn(1),
                MailGiven => AskBrain::Given(1),
                MailWorth => AskBrain::Worth { talk: 1, worth: false, always: true },
                MailReads => AskBrain::Reads(None),
                MailNow => AskBrain::Now,
                MailToNew => to(DoTalk::New),
                MailToSeen => to(DoTalk::Seen),
                MailToDone => to(DoTalk::Done),
                MailToLater => to(DoTalk::Later(4_000_000_000_000)),
                MailToTopic => to(DoTalk::Topic("Bread".into())),
                // A pretend host has its messages in its own folder, and there are none.
                MailFromMessages => from("messages", DoFeed::Messages),
                MailFromOn => from("messages", DoFeed::On(false)),
                MailFromAgents => from("messages", DoFeed::Agents(true)),
                MailFromAsks => from("messages", DoFeed::Asks(true)),
                MailNames => AskBrain::Names("ada".into()),
                _ => unreachable!(),
            };
            return send(get(Get::Inbox(ask)), None);
        }
        // There is no such letter, and that is said.
        MailFiles => return send(get(Get::Inbox(AskBrain::Files(i64::MAX))), missing),
        MailCardFiles => return send(get(Get::Inbox(AskBrain::CardFiles(DecisionId::new()))), missing),
        MailAttached => {
            let ask = AskBrain::Attached { letter: i64::MAX, file: brain::Attached::default() };
            return send(get(Get::Inbox(ask)), missing);
        }
        // No mailbox is connected here, so none of them is there, and nothing leaves a day that is only played.
        LetterBegin | LetterKeep | LetterFile | LetterNoFile | LetterFrom | LetterSend | LetterBack | LetterDrop => {
            let (id, says) = (Uuid::now_v7(), Says::default());
            let feed = String::from("mail:none");
            let (does, no) = match verb {
                LetterBegin => (DoLetter::Begin { id, feed, begins: Begins::New, talk: None }, missing),
                LetterKeep => (DoLetter::Keep { id, says }, missing),
                LetterFile => (DoLetter::File { id, path: "never/made.txt".into(), gift: false }, Some(NoCode::Failed)),
                LetterNoFile => (DoLetter::NoFile { id, name: "made.txt".into() }, missing),
                LetterFrom => (DoLetter::From { id, feed }, missing),
                LetterSend => (DoLetter::Send { id, says }, missing),
                LetterBack => (DoLetter::Back(id), missing),
                LetterDrop => (DoLetter::Drop(id), None),
                _ => unreachable!(),
            };
            return send(get(Get::Inbox(AskBrain::Letter(does))), no);
        }
        MailPull => return send(get(Get::Inbox(AskBrain::Pull(DecisionId::new()))), Some(NoCode::Failed)),
        MailFromMeetings => {
            let does = DoFeed::Meetings(String::new());
            return send(get(Get::Inbox(AskBrain::Feed { key: "meetings".into(), does })), invalid);
        }
        GetPlaces => return send(get(Get::Places(work.thread)), None),
        // Only a session with an agent goes on elsewhere, and whether one of these has one hangs on what was pressed before.
        GetElsewhere => return send(get(Get::Elsewhere(gone)), Some(NoCode::Failed)),
        GetShow => {
            let what = nova_model::InFront::Page(nova_model::ThingId::new());
            return send(get(Get::Show { thing: work.thread, what }), missing);
        }
        GetFolders => {
            let at = world.hosts[0].dir.path().display().to_string();
            return send(get(Get::Folders(at)), None);
        }
        GetFile => return send(get(Get::File { thing: work.thread, name: "never/made.txt".into(), at: 0 }), missing),
        GetJoin => {
            let (link, digits) = ("not a link".into(), "000000".into());
            return send(get(Get::Join { link, digits }), Some(NoCode::Failed));
        }
        GetOnline => return send(get(Get::Online), None),
        GetNames => return send(get(Get::Names { workspace: work.project, thing: work.thread }), None),
        GetSlashes => {
            return send(get(Get::Slashes { workspace: work.project, agent: "pretend".into(), typed: true }), None);
        }
        GetSkills => return send(get(Get::Skills(work.project)), None),
        // This window sits at another computer, so none of it reaches the logs of this one.
        GetSessions => return send(get(Get::Sessions), ended),
        GetSessionsThere => return send(get(Get::SessionsThere), ended),
        Bring => {
            let (id, agent, session) = (ThingId::new(), fine().agent, name);
            return send(act(Act::Bring { id, agent, session, folder: String::new(), size: 0, ask: None }), ended);
        }
        GetSkillLinks => {
            return send(get(Get::SkillLinks { workspace: work.project, link: "file:///notes".into() }), invalid);
        }
        AddSkill => {
            let source =
                nova_model::SkillSource::Talk { thing, items: vec![], name, description: "No messages.".into() };
            return send(act(Act::AddSkill { workspace: work.project, source }), invalid);
        }
        SwitchSkill => {
            let skill = nova_model::SkillId::Project("notes".into());
            return send(act(Act::SwitchSkill { workspace: work.project, skill, on: false }), None);
        }
        // None is there, so none goes and none comes back.
        RemoveSkill => {
            let (id, skill) = (nova_model::SkillGoneId::new(), nova_model::SkillId::Project("notes".into()));
            return send(act(Act::RemoveSkill { id, workspace: work.project, skill, is: None }), missing);
        }
        BringSkill => {
            let id = nova_model::SkillGoneId::new();
            return send(act(Act::BringSkill { id, workspace: work.project }), missing);
        }
        GetSkillWays => return send(get(Get::SkillWays(work.project)), None),
        GetOwnSkills => return send(get(Get::OwnSkills(vec!["notes".into()])), None),
        // Every part is asked for real, whatever else goes on. This one writes to the disk.
        GetCheck => return send(get(Get::Check(Part::Here)), None),
        // The pretend agent has no program of its own, so none is chosen.
        Program => return send(act(Act::Program { agent: "pretend".into(), file: None }), None),
        // What is so already. Anything else would change what the agents of this player do.
        Clear => return send(act(Act::Clear), None),
        Rights => return send(act(Act::Rights(nova_model::Rights::All)), None),
        RightsHere => {
            return send(act(Act::RightsHere { thing: work.thread, rights: Some(nova_model::Rights::All) }), None);
        }
        DropLasting => {
            let (agent, tool) = ("pretend".into(), nova_model::Tool::Other("Chrome".into()));
            let it = nova_model::Lasting { agent, tool, target: String::new() };
            return send(act(Act::DropLasting(it)), None);
        }
        GetLibraryAfter => return send(get(Get::LibraryAfter(0, nova_model::PieceId::new())), None),
        GetGiven => return send(get(Get::Given), None),
        GetMoments => return send(get(Get::Moments(AskMoments { count: 9, ..AskMoments::default() })), None),
        GetShowed => return send(get(Get::Showed { thing, id: ItemId::new() }), missing),
        GetShared => return send(get(Get::Shared { thing, id: item() }), None),
        GetPrints => return send(get(Get::Prints { thing, item: nova_model::ItemId::new(), had: 0 }), None),
        GetSeen => return send(get(Get::Seen { thing, item: nova_model::ItemId::new() }), missing),
        GetPicture => {
            return send(
                get(Get::Picture { thing: work.thread, name: "never/made.png".into(), dots: [720, 300] }),
                missing,
            );
        }
        GetHops => return send(get(Get::Hops { thing, before: None }), None),
        // This line comes from another computer, and only a window of the computer itself may.
        GetRuns => {
            let it = Get::Runs { thing: store.terminal, id: Uuid::now_v7(), command: "till".into() };
            return send(get(it), ended);
        }
        // So does this one. What a computer has is asked by its own window alone.
        GetCarry => return send(get(Get::Carry(nova_model::carry::AskCarry::Has(Vec::new()))), ended),
        GetSigned => return send(get(Get::Signed(Vec::new())), ended),
        GetPasswords => {
            let it = nova_model::passwords::AskPasswords::Count { road: "nobody".into() };
            return send(get(Get::Passwords(it)), ended);
        }
        GetUnknown => return send(get(Get::Unknown(json!({"future_read":{}}))), invalid),
        // A normal window is not a running agent. Each of these late requests must be refused.
        ToolFind => return send(tool(Want::Find { words: name }), ended),
        ToolInbox => {
            let want = Want::Inbox { words: name, from: String::new(), source: String::new(), days: None, id: None };
            return send(tool(want), ended);
        }
        ToolDraw => return send(tool(Want::Draw { page: String::new(), steps: serde_json::json!([]) }), ended),
        ToolFindTool => return send(tool(Want::FindTool { words: name }), ended),
        ToolUseTool => return send(tool(Want::UseTool { tool: name, arguments: Default::default() }), ended),
        ToolRead => return send(tool(Want::Read { what: name, from: None }), ended),
        ToolRun => {
            return send(tool(Want::Run { page: "Preview".into(), program: "return 1".into(), ask: None }), ended);
        }
        ToolSay => {
            let want = Want::Say {
                to: "Receipt".into(),
                words: name,
                take: false,
                model: None,
                when: When::Next,
                wait: false,
                wake: false,
            };
            return send(tool(want), ended);
        }
        ToolStart => {
            return send(
                tool(Want::Start {
                    words: name,
                    name: None,
                    agent: None,
                    model: None,
                    effort: None,
                    project: None,
                    folder: None,
                    alone: false,
                    copy: false,
                    part: None,
                    follows: None,
                    computer: None,
                    bring: false,
                }),
                ended,
            );
        }
        ToolOpen => {
            return send(
                tool(Want::Open {
                    what: "https://example.invalid/".into(),
                    side: None,
                    read: false,
                    asked: false,
                    wake: false,
                }),
                ended,
            );
        }
        ToolBorrow => return send(tool(Want::Borrow { window: name, why: String::new() }), ended),
        ToolAsk => {
            return send(tool(Want::Ask { question: name, why: String::new(), answers: vec!["Yes".into()] }), ended);
        }
        ToolRemember => {
            return send(
                tool(Want::Remember {
                    words: name,
                    project: None,
                    instead: None,
                    corrected: false,
                    place: None,
                    own: None,
                }),
                ended,
            );
        }
        ToolForget => return send(tool(Want::Forget { what: name }), ended),
        ToolRoutine => {
            return send(
                tool(Want::Routine {
                    name: None,
                    what: Some(name),
                    when: Some("every day at 8".into()),
                    which: None,
                    state: None,
                    project: None,
                    a_day: None,
                    minutes: None,
                }),
                ended,
            );
        }
        ToolErrand => {
            return send(
                tool(Want::Errand { what: Some(name), which: None, thread: None, state: None, say: None }),
                ended,
            );
        }
        ToolPlan => {
            return send(
                tool(Want::Plan {
                    title: None,
                    why: None,
                    steps: vec![],
                    change: false,
                    project: None,
                    state: None,
                    came: None,
                }),
                ended,
            );
        }
        ToolBring => return send(tool(Want::Bring { find: name }), ended),
        ToolGoal => {
            let goal = Want::Goal { command: "true".into(), files: vec![], at_most: None, at_least: None };
            return send(tool(goal), ended);
        }
        ToolShow => {
            let show = Want::Show { shape: Shape::Table, title: name, columns: vec![], rows: vec![] };
            return send(tool(show), ended);
        }
        ToolPart => {
            let part = Want::Part { kind: PartKind::Form, title: name, columns: vec![], rows: vec![] };
            return send(tool(part), ended);
        }
        ToolTellPerson => return send(tool(Want::TellPerson { words: name }), ended),
        ToolQuery => return send(tool(Want::Query { sql: "SELECT * FROM talks".into(), words: String::new() }), ended),
        ToolChange => {
            let change = Want::Change { does: "done".into(), talks: vec![1], sql: String::new(), to: None };
            return send(tool(change), ended);
        }
        ToolCheck => return send(tool(Want::Check {}), ended),
        ToolSettings => return send(tool(Want::Settings { what: None, to: None }), ended),
        ToolApp => return send(tool(Want::App { deed: Deed::Show, what: None, to: None }), ended),
        ToolGaveUp => return send(tool(Want::GaveUp), ended),
        LookLook => return send(look(AskChanges::Look { thing: gone, span: Span::Last }), missing),
        LookFiles => return send(look(AskChanges::Files { look: expired, from: 0 }), late),
        LookLines => return send(look(AskChanges::Lines { look: expired, file: 0, from: 0, count: 1 }), late),
        LookBoth => return send(look(AskChanges::Both { look: expired, files: vec![0] }), late),
        LookFile => return send(look(AskChanges::File { thing: gone, path: name }), missing),
        LookSmall => return send(look(AskChanges::Small { thing: gone, path: name }), missing),
        LookPull => return send(look(AskChanges::Pull { thing: gone, fresh: true }), missing),
        LookPulls => return send(look(AskChanges::Pulls { thing: gone }), missing),
        LookLog => return send(look(AskChanges::Log { thing: gone, job: 1 }), missing),
        ChangesKeep => {
            return send(change(DoChanges::Keep { thing: gone, span: Span::Last, what, kept: true }), missing);
        }
        ChangesKeepOwn => return send(change(DoChanges::KeepOwn { thing: gone, span: Span::Last }), missing),
        ChangesDrop => return send(change(DoChanges::Drop { thing: gone, span: Span::Last, what }), missing),
        ChangesUndo => return send(change(DoChanges::Undo { thing: gone }), missing),
        ChangesCommit => {
            return send(change(DoChanges::Commit { thing: gone, span: Span::Last, message: name, kept: 1 }), missing);
        }
        ChangesCommitAll => {
            let all = DoChanges::CommitAll { thing: gone, span: Span::Last, message: name, look: expired };
            return send(change(all), missing);
        }
        ChangesReady => return send(change(DoChanges::Ready { thing: gone, who: String::new() }), missing),
        LookBranches => return send(look(AskChanges::Branches { thing: gone }), missing),
        ChangesSwitch => return send(change(DoChanges::Switch { thing: gone, name }), missing),
        ChangesBranch => return send(change(DoChanges::Branch { thing: gone, name }), missing),
        ChangesPush => return send(change(DoChanges::Push { thing: gone, head: String::new() }), missing),
        ChangesAnswer => {
            let all = DoChanges::Answer { thing: gone, url: String::new(), talk: None, words: name };
            return send(change(all), missing);
        }
        ChangesSettle => {
            let all = DoChanges::Settle { thing: gone, url: String::new(), talk: name, settled: true };
            return send(change(all), missing);
        }
        ChangesNext => {
            let all = DoChanges::Next { thing: gone, head: String::new(), next: Next::Ready };
            return send(change(all), missing);
        }
        ChangesAgain => return send(change(DoChanges::Again { thing: gone, job: 1 }), missing),
        ChangesPublish => {
            return send(
                change(DoChanges::Publish {
                    thing: gone,
                    head: String::new(),
                    to: String::new(),
                    title: name,
                    text: String::new(),
                }),
                missing,
            );
        }
        ControlReply => {
            return send(act(Act::Control(DoControl::Reply { decision: DecisionId::new(), text: name })), missing);
        }
        ControlRule => return send(act(Act::Control(DoControl::Rule { id: RuleId::new(), text: name })), None),
        ControlDropRule => return send(act(Act::Control(DoControl::DropRule { id: slot.rule.expect("rule") })), None),
        ControlAskAgain => desk.ask_again(thread(), ask()),
        RoomInvite => {
            return send(
                room(DoRoom::Invite {
                    workspace: false,
                    thing,
                    guest: PersonId::new(),
                    may: May::Write,
                    see: See::FromNow,
                }),
                None,
            );
        }
        RoomLet => desk.let_guest(thing, guest::VISITOR, May::Write),
        RoomEnd => desk.end_guest(thing, slot.guest.expect("invitation")),
        RoomName => desk.call_me(thing, guest::PUBLIC),
        PhoneRead => {
            let card = crate::reading::Card { index, thread: thing, item: item() };
            let up = actor
                .copies
                .press(desk, card)
                .ok_or_else(|| issue("copy", "the open shared file had no Read press"))?;
            actor.send(home, up, "")?;
            return Ok(Receipt::Window);
        }
        PhoneName => {
            if !tab::act(desk, &json!({"action":"open","thread":thing}).to_string()) {
                return Err(issue("name", "the phone could not open the room"));
            }
            let view = tab::view(desk);
            let was = view["people"]
                .as_array()
                .and_then(|people| people.iter().find(|p| p["me"] == true))
                .and_then(|p| p["name"].as_str())
                .ok_or_else(|| issue("name", "the phone could not identify its person"))?;
            let shown = if world.fault == "misname" { "Other" } else { &name };
            let message = json!({"action":"name","thread":thing,"was":was,"name":shown});
            if !tab::act(desk, &message.to_string()) {
                return Err(issue("name", "the phone rejected its own room name"));
            }
            actor.flush("")?;
            if actor.presses[before..] != [(home, RoomName)] {
                return Err(issue("name", "the phone did not send exactly one name"));
            }
            return Ok(Receipt::Window);
        }
        PhoneLeave => {
            let message = json!({"action":"leave","thread":thing,"discard":false});
            if tab::leave(desk, &message.to_string()) != Some(nova_desk::Reach::Here) {
                return Err(issue("leave", "the guest phone could not leave the open room"));
            }
            if world.fault == "stay" {
                let _ = desk.take();
            } else {
                actor.flush("")?;
            }
            return Ok(Receipt::Window);
        }
        RoomLeave => return send(room(DoRoom::Leave { thing }), invalid),
        RoomUnshare => desk.unshare(thing, item()),
        ShareFile => return send(put(Share::File { path: store.file.clone() }), None),
        ShareChange => return send(put(Share::Change { thing: gone, span: Span::Last }), missing),
        ShareThing => return send(put(Share::Thing(work.page)), None),
        PlanStart => {
            let old = nova_model::plans::DoPlan::Start { thing: thread(), times: 0 };
            return send(act(Act::Plan(old)), late);
        }
        PlanTake | PlanTitle | PlanWhy | PlanRules | PlanBegin | PlanStop | PlanRemove | PlanKeep | PlanPutOff
        | PlanAgain | PlanTell | PlanWish | StepNew | StepWords | StepDoneWhen | StepNeeds | StepBy | StepFolder
        | StepAfter | StepDone | StepGone => desk.do_plan(slot.plan.clone().expect("a plan for this press")),
        Draft => {
            return send(
                act(Act::Draft(DoDraft {
                    thing: thread(),
                    draft: DraftId::of(thread(), Uuid::now_v7()),
                    on: "Counter".into(),
                    text: name,
                    again: false,
                    over: vec![],
                    last: None,
                })),
                None,
            );
        }
        ServerSwitch | ServerSwitchIn | ServerMail | ServerTry | ServerSignOut | ServerDrop | ServerAgents
        | ServerMay | ServerThinks => {
            let id = ServerId::new();
            let change = match verb {
                ServerSwitch => DoServer::Switch { id, on: false },
                ServerSwitchIn => DoServer::SwitchIn { id, workspace: work.project, on: true },
                ServerMail => DoServer::Mail { id, on: true },
                ServerTry => DoServer::Try { id },
                ServerSignOut => DoServer::SignOut { id },
                ServerDrop => DoServer::Drop { id },
                ServerAgents => DoServer::Agents { id, on: true },
                ServerThinks => DoServer::Thinks { id, on: true },
                ServerMay => DoServer::May { id, may: servers::May::Agents },
                _ => unreachable!(),
            };
            return send(act(Act::Server(change)), missing);
        }
        AskServerAdd => return send(get(Get::Server(AskServer::Add { text: String::new(), mail: false })), invalid),
        // Wire is a second computer. No service lookup or browser address goes back over that road.
        AskServerSignIn => {
            return send(get(Get::Server(AskServer::SignIn { server: ServerId::new() })), Some(NoCode::Forbidden));
        }
        AskServerPreview => {
            return send(get(Get::Server(AskServer::Preview { folder: String::new() })), Some(NoCode::Forbidden));
        }
        AskServerInstall => {
            let ask = AskServer::Install { folder: String::new(), id: Uuid::now_v7(), selected: vec![] };
            return send(get(Get::Server(ask)), Some(NoCode::Forbidden));
        }
        // Which plugins are here another computer of the person hears, and nothing of what they run (#727).
        AskServerPlugins => return send(get(Get::Server(AskServer::Plugins)), None),
        // It says which and how often, and nothing of the services themselves.
        AskServerUses => return send(get(Get::Server(AskServer::Uses)), None),
        AskServerRemovePlugin => {
            return send(get(Get::Server(AskServer::RemovePlugin { id: Uuid::now_v7() })), Some(NoCode::Forbidden));
        }
        AskServerList => return send(get(Get::Server(AskServer::List { proof: String::new() })), ended),
        PhoneFold | PhoneMore => {
            let (key, action) = if verb == PhoneFold {
                ("default", json!({"action":"fold", "group":null}))
            } else {
                ("folders", json!({"action":"more", "folders":true}))
            };
            let control =
                |screen: serde_json::Value| screen["left"].as_array()?.iter().find(|r| !r[key].is_null()).cloned();
            let shown = control(tab::view(desk)).ok_or_else(|| issue("setup", format!("no {key} on the phone")))?;
            if !tab::act(desk, &action.to_string()) {
                return Err(issue("press", format!("phone rejected {verb:?}")));
            }
            actor.flush("")?;
            if control(tab::view(&actor.desk)).is_none_or(|new| new == shown) {
                return Err(issue("press", format!("{verb:?} did not change the list")));
            }
            return Ok(Receipt::Window);
        }
        PhonePin | PhoneRename | PhoneGroup | PhoneSettle => {
            let id = json!(thread());
            let view = tab::view(desk);
            if !view["left"].as_array().is_some_and(|rows| rows.iter().any(|row| row["thread"] == id)) {
                return Err(issue("setup", format!("no session for {verb:?} on the phone")));
            }
            let row = view["threads"]
                .as_array()
                .and_then(|all| all.iter().find(|t| t["id"] == id))
                .ok_or_else(|| issue("setup", "missing session name"))?;
            let (sent, action) = match verb {
                PhonePin => (Pin, json!({"action":"pin", "thread":id, "pinned":true})),
                PhoneRename => (Rename, json!({"action":"rename", "thread":id, "was":row["name"], "name":name})),
                PhoneGroup => (Group, json!({"action":"group", "thread":id, "was":row["in"], "group":name})),
                PhoneSettle => (Settle, json!({"action":"settle", "thread":id, "settled":true})),
                _ => unreachable!(),
            };
            if !tab::act(desk, &action.to_string()) {
                return Err(issue("press", format!("phone rejected {verb:?}")));
            }
            actor.flush("")?;
            if !actor.presses[before..].contains(&(home, sent)) {
                return Err(issue("press", format!("{verb:?} did not reach its host link")));
            }
            return Ok(Receipt::Window);
        }
        InboxHalt => {
            finger::press(actor, &json!({"action":"halt", "thread":thread()}))
                .ok_or_else(|| issue("press", "the phone stops nobody"))?;
            actor.flush("")?;
            if actor.presses[before..] != [(home, Stop)] {
                return Err(issue("press", format!("{verb:?} did not reach its host link")));
            }
            return Ok(Receipt::Window);
        }
        // No letter lies in these shops. The place shows and goes again, and nothing in it may be taken for one.
        InboxSent | InboxOlder | InboxSettled => {
            let shows = |actor: &mut Player| actor.inbox.view(&actor.desk).is_some_and(|it| it["sent"].is_object());
            let press = |actor: &mut Player, it| finger::press(actor, &it).is_some();
            if !press(actor, json!({"action":"sent", "on":true})) || !shows(actor) {
                return Err(issue("press", "what was sent does not show on the phone"));
            }
            if verb == InboxOlder && !press(actor, json!({"action":"older"})) {
                return Err(issue("press", "the phone shows no more of what was sent"));
            }
            if verb == InboxSettled && press(actor, json!({"action":"settled", "talk":"1"})) {
                return Err(issue("press", "the phone settled a letter that is not there"));
            }
            if !press(actor, json!({"action":"sent", "on":false})) || shows(actor) {
                return Err(issue("press", "what was sent stays on the phone"));
            }
            actor.flush("")?;
            return Ok(Receipt::Window);
        }
        InboxTurn | InboxPress | InboxReply | InboxTicked | InboxUndo => {
            let here = finger::at(Need::Asks(thread()));
            let card = finger::cards(actor)?.into_iter().find(|it| it["at"] == here);
            let card = card.ok_or_else(|| issue("setup", format!("no question for {verb:?} in the phone's Inbox")))?;
            let refused = || issue("press", format!("the phone declined {verb:?}: {card}"));
            let sent: &[Verb] = match verb {
                InboxTurn => {
                    let turn = json!({"action":"turn", "at":here});
                    let open =
                        |actor: &mut _| finger::rows(actor).iter().any(|it| it["at"] == here && it["card"].is_object());
                    let was = open(actor);
                    finger::press(actor, &turn).ok_or_else(refused)?;
                    if open(actor) == was {
                        return Err(issue("press", "a row of the phone's Inbox does not turn"));
                    }
                    &[]
                }
                InboxPress => {
                    finger::press(actor, &finger::command(&card, "No")?).ok_or_else(refused)?;
                    &[Answer]
                }
                InboxReply => {
                    let own =
                        card["card"]["buttons"].as_array().into_iter().flatten().find(|it| !it["writes"].is_null());
                    let own = own.ok_or_else(|| issue("press", "own words have no button on the phone"))?;
                    let reply = json!({"action":"reply", "at":here, "seen":card["seen"], "button":own["n"], "text":step.words()});
                    finger::press(actor, &reply).ok_or_else(refused)?;
                    &[Answer]
                }
                // No pretend agent asks for several at once. Then nothing may be taken for one.
                InboxTicked => {
                    if finger::press(actor, &json!({"action":"ticked", "at":here, "seen":card["seen"]})).is_some() {
                        return Err(issue("press", "the phone answered with ticks where there are none"));
                    }
                    &[]
                }
                _ => {
                    // Until when goes by the hour.
                    let until = json!(actor.desk.later().1);
                    let later = finger::command(&card, "Later")?;
                    if card["card"]["buttons"][later["button"].as_u64().unwrap_or(0) as usize]["note"] != until {
                        return Err(issue("inbox", format!("Later does not say {until}: {card}")));
                    }
                    finger::press(actor, &later).ok_or_else(refused)?;
                    // Another answer of a moment ago may stand below it. The newest has the highest number.
                    let just = finger::chose(actor).into_iter().max_by_key(|it| it["just"].as_u64());
                    let just = just.ok_or_else(|| issue("press", "nothing to take back"))?;
                    finger::press(actor, &json!({"action":"undo", "just":just["just"]})).ok_or_else(refused)?;
                    &[Later, Later]
                }
            };
            actor.flush("")?;
            if !actor.presses[before..].iter().map(|it| it.1).eq(sent.iter().copied()) {
                return Err(issue("press", format!("{verb:?} sent {:?}", &actor.presses[before..])));
            }
            return Ok(Receipt::Window);
        }
        PhoneUnfold | PhoneAgain | PhoneTakeBack | PhoneNow | PhoneStopCall | PhonePrints | PhoneGoesOn
        | PhoneStays | PhoneModels | PhoneOlderModels | PhoneModel | PhoneEffort | PhoneForNew | PhoneProject
        | PhoneComputer | PhoneLook | PhoneLetter | PhoneOlderLetters => {
            let mut tap = |message: serde_json::Value| {
                let done = tab::act(desk, &message.to_string());
                done.then(|| tab::view(desk))
                    .ok_or_else(|| issue("press", format!("phone rejected {verb:?}: {message}")))
            };
            let old = matches!(
                verb,
                PhoneUnfold
                    | PhoneAgain
                    | PhoneTakeBack
                    | PhoneNow
                    | PhoneStopCall
                    | PhonePrints
                    | PhoneGoesOn
                    | PhoneStays
                    | PhoneLook
                    | PhoneLetter
                    | PhoneOlderLetters
            );
            let target = json!(slot.thread.unwrap_or(thing));
            let mut screen =
                tap(if old { json!({"action":"open", "thread":target}) } else { json!({"action":"new"}) })?;
            let on = screen["current"].clone();
            let row = |screen: &serde_json::Value, key: &str| {
                let all = screen["rows"].as_array().into_iter().flatten();
                all.into_iter().rev().find(|it| !it[key].is_null()).map(|it| it["id"].clone())
            };
            if matches!(verb, PhoneModel | PhoneEffort | PhoneForNew | PhoneOlderModels) {
                screen = tap(json!({"action":"models", "thread":on}))?;
            }
            let gone = || issue("setup", format!("nothing for {verb:?} on the phone"));
            let sent = match verb {
                PhoneUnfold => {
                    let id = row(&screen, "fold").ok_or_else(gone)?;
                    let after = tap(json!({"action":"unfold", "thread":on, "row":id}))?;
                    if after["rows"] == screen["rows"] {
                        return Err(issue("press", "what was done does not unfold on the phone"));
                    }
                    None
                }
                PhoneAgain | PhoneTakeBack | PhoneNow => {
                    let (action, sent) = match verb {
                        PhoneAgain => ("again", SendAgain),
                        PhoneNow => ("now", SendNow),
                        _ => ("take_back", TakeBack),
                    };
                    tap(json!({"action":action, "thread":on, "item":item()}))?;
                    Some(sent)
                }
                PhoneStopCall => {
                    let call = screen["runs"]["behind"][0]["call"].as_str().ok_or_else(gone)?;
                    tap(json!({"action":"stop_call", "thread":on, "call":call}))?;
                    Some(StopCall)
                }
                PhoneGoesOn => {
                    let one =
                        screen["helping"]["all"].as_array().into_iter().flatten().find(|it| it["next"][0] == "Restart");
                    tap(
                        json!({"action":"goes_on", "thread":on, "helper":one.ok_or_else(gone)?["thread"], "without":false}),
                    )?;
                    Some(Say)
                }
                PhoneStays => {
                    let later = screen["later"][0].as_str().ok_or_else(gone)?;
                    tap(json!({"action":"stays", "thread":on, "decision":later}))?;
                    Some(Undo)
                }
                PhoneModels => {
                    let list = tap(json!({"action":"models", "thread":on}))?;
                    list["choosing"]["rows"].as_array().filter(|all| !all.is_empty()).ok_or_else(gone)?;
                    None
                }
                PhoneOlderModels => {
                    tap(json!({"action":"older_models", "group":0}))?;
                    None
                }
                PhoneModel => {
                    let rows = screen["choosing"]["rows"].as_array().into_iter().flatten();
                    let other = rows.into_iter().rfind(|it| it["n"].is_u64()).ok_or_else(gone)?;
                    let after = tap(json!({"action":"model", "n":other["n"], "name":other["name"]}))?;
                    if after["model"][0] != other["title"] {
                        return Err(issue(
                            "press",
                            format!("{} is chosen, {} answers", other["title"], after["model"]),
                        ));
                    }
                    None
                }
                PhoneEffort => {
                    tap(json!({"action":"effort", "step":0}))?;
                    None
                }
                PhoneForNew => {
                    // Whichever new chats begin with now, one of the others is there to press.
                    let rows = screen["choosing"]["rows"].as_array().into_iter().flatten();
                    let others: Vec<_> = rows.filter(|it| it["n"].is_u64()).cloned().collect();
                    let is = |screen: &serde_json::Value| !screen["choosing"]["for_new"].is_null();
                    for it in others {
                        if !is(&screen) {
                            screen = tap(json!({"action":"model", "n":it["n"], "name":it["name"]}))?;
                        }
                    }
                    let after = tap(json!({"action":"for_new"}))?;
                    let next = tap(json!({"action":"new"}))?;
                    if is(&after) || next["model"] != after["model"] {
                        return Err(issue("press", format!("{} is mine, {} begins", after["model"], next["model"])));
                    }
                    None
                }
                PhoneProject => {
                    let one = &screen["places"]["projects"][0];
                    let after = tap(json!({"action":"project", "thread":on, "project":one["id"]}))?;
                    if after["places"]["project"] != one["name"] {
                        return Err(issue("press", "the phone did not take the project"));
                    }
                    None
                }
                PhoneComputer => {
                    let one = &screen["places"]["computers"][0];
                    tap(json!({"action":"computer", "thread":on, "n":one[0], "name":one[1]}))?;
                    None
                }
                PhoneLetter => {
                    // What came back was said in the talk of the helper, and the press leads there.
                    let all = screen["letters"]["all"].as_array().into_iter().flatten();
                    let one =
                        all.into_iter().find(|it| it["answer"] == true && it["there"] == true).ok_or_else(gone)?;
                    let after = tap(json!({"action":"letter", "thread":on, "id":one["id"], "answer":true}))?;
                    if after["current"] == on {
                        return Err(issue("press", "a message does not lead to where it was said"));
                    }
                    None
                }
                PhonePrints => {
                    let call = screen["runs"]["behind"][0]["call"].as_str().ok_or_else(gone)?;
                    let mut prints = tab::Prints::default();
                    if !prints.act(desk, &json!({"action":"prints", "thread":on, "calls":[call]}).to_string()) {
                        return Err(issue("press", "what a command prints does not open"));
                    }
                    for up in prints.asks(desk, true) {
                        actor.send(home, up, "")?;
                    }
                    None
                }
                PhoneOlderLetters => {
                    // Those that are here are all there are, so nothing has to be fetched.
                    screen["letters"]["all"].as_array().filter(|all| !all.is_empty()).ok_or_else(gone)?;
                    tap(json!({"action":"older_letters", "thread":on}))?;
                    None
                }
                _ => {
                    // The answer is for a sheet that nobody has open here. The tests of nova-road read one.
                    let look = json!({"action":"look", "thread":on, "file":"hours.txt", "request":1});
                    let up = tab::Reading::default().ask(desk, &look.to_string()).ok_or_else(gone)?;
                    actor.send(home, up, "")?;
                    None
                }
            };
            actor.flush("")?;
            if sent.is_some_and(|v| !actor.presses[before..].contains(&(home, v))) {
                return Err(issue("press", format!("{verb:?} did not reach its host link")));
            }
            return Ok(Receipt::Window);
        }
        PhoneRecover => {
            // A late recovery cannot overwrite the box that the phone still shows.
            let mut draft = tab::Draft::default();
            draft.shown(desk);
            let on = desk.front().thing().unwrap_or(thing);
            let before = desk.paper(on).text.to_owned();
            let message = json!({"action":"recover","thread":on,"text":name});
            if draft.finish(desk, &message.to_string()) || desk.paper(on).text != before {
                return Err(issue("draft", "recovery overwrote a live box"));
            }
            return Ok(Receipt::Window);
        }
        PhoneDraft => {
            let t = thread();
            // The phone can only choose Both from the box it actually shows.
            let early = (world.fault == "early").then(|| tab::view(desk));
            // The edit was already on the page when the first draft arrived.
            for message in
                [json!({"action":"open","thread":t}), json!({"action":"edit","thread":t,"text":name,"was":""})]
            {
                if !tab::act(desk, &message.to_string()) {
                    return Err(issue("press", "the phone did not type its own draft"));
                }
            }
            let view = early.unwrap_or_else(|| tab::view(desk));
            let other = &view["also"]["draft"];
            if view["current"] != json!(t)
                || view["draft"] != name
                || other.is_null()
                || view["also"]["text"] != "From the counter"
                || !view["also"]["ways"].as_array().is_some_and(|ways| ways.iter().any(|w| w[0] == "both"))
            {
                return Err(issue("draft", "Both needs the open phone box, the local edit and the other draft"));
            }
            let both = json!({"action":"draft","thread":t,"draft":other,"rev":view["also"]["rev"],"with":"both"});
            if !tab::act(desk, &both.to_string()) {
                return Err(issue("press", "the phone declined Both"));
            }
            actor.flush("")?;
            if !actor.presses[before..].contains(&(home, Draft)) {
                return Err(issue("press", "Both did not reach the host link"));
            }
            return Ok(Receipt::Window);
        }
        RoutinePut => {
            return send(
                act(Act::Routine(DoRoutine::Put {
                    id: RoutineId::new(),
                    text: format!("Every 12 hours say {name}"),
                    project: None,
                    name: None,
                })),
                None,
            );
        }
        RoutinePause => desk.do_routine(DoRoutine::Pause { id: routine(), paused: true }),
        RoutineLimit => desk.do_routine(DoRoutine::Limit { id: routine(), a_day: 3, minutes: 5 }),
        RoutineModel => desk.do_routine(DoRoutine::Model { id: routine(), pick: Some(fine()) }),
        RoutineAsYou => desk.do_routine(DoRoutine::AsYou { id: routine(), on: index % 2 == 0 }),
        RoutineNow => desk.do_routine(DoRoutine::Now { id: routine() }),
        RoutineDrop => desk.do_routine(DoRoutine::Drop { id: routine() }),
        TerminalOpen => return send(terminal(TerminalUp::Open { size, front: true, pen: None }), None),
        TerminalClose => return send(terminal(TerminalUp::Close), None),
        TerminalSize => return send(terminal(TerminalUp::Size { size, front: true }), None),
        TerminalType => {
            return send(
                terminal(TerminalUp::Type { pen: Uuid::now_v7(), run, at: 0, bytes: b"till\r".to_vec() }),
                None,
            );
        }
        TerminalSeen => return send(terminal(TerminalUp::Seen { n: 1 }), None),
        TerminalAgain => return send(terminal(TerminalUp::Again { after: run }), None),
        TerminalPast => {
            return send(terminal(TerminalUp::Past { from: Spot::Line { line: 0, col: 0 }, count: 8 }), None);
        }
        TerminalFind => return send(terminal(TerminalUp::Find { text: "till".into(), count: 3 }), None),
        TerminalWords => return send(terminal(TerminalUp::Words { era: 0, from: (0, 0), to: (0, 4) }), None),
        KeyNew | KeyNewHere | KeyClose | KeyReopen | KeyControl | KeyInbox | KeySettings | KeyWaiting | KeyUsage
        | KeySize | KeyNova | KeyList | KeyAlone | KeySettle | KeySplit | KeyLastTab | KeyLastTabBack | KeyTab
        | KeyPane | KeyFind | KeyEscape => {
            let choices: Vec<_> = KEYS.iter().filter(|key| Verb::command(&key.1) == verb).collect();
            if choices.is_empty() {
                return Err(issue("setup", "no key for command"));
            }
            if verb == KeySettle {
                desk.go(View::Thing(world.work[2].page));
            }
            desk.run(choices[index % choices.len()].1);
            actor.flush("")?;
            return Ok(Receipt::Window);
        }
        PhonePut => {
            let t = slot.thread.unwrap_or(thing);
            let edit = |text: &str| json!({"action":"edit","thread":t,"text":text}).to_string();
            if !tab::act(desk, &json!({"action":"open","thread":t}).to_string()) || !tab::act(desk, &edit("@library")) {
                return Err(issue("press", "the phone did not type"));
            }
            // With others in the room it offers nothing there.
            let rows = tab::view(desk)["names"].as_array().cloned().unwrap_or_default();
            if let Some(n) = rows.iter().position(|it| it[0] == "library") {
                let put = json!({"action":"put","thread":t,"text":"@library","n":n,"name":"Library"});
                if !tab::act(desk, &put.to_string()) || tab::view(desk)["draft"] != "@Library " {
                    return Err(issue("press", "the phone did not put it into the words"));
                }
            }
            tab::act(desk, &edit(""));
            actor.flush("")?;
            return Ok(Receipt::Window);
        }
        PhoneNew | PhoneOpen | PhoneEdit | PhoneSend | PhoneSteer | PhoneChoose | PhonePicks | PhoneAside
        | PhoneStop | PhonePlan | PhoneOlder | PhoneRoutine | PhonePause => {
            let target = slot.thread.unwrap_or(thing);
            let revision = if verb == PhonePause {
                let screen = tab::view(desk);
                let row = screen["routines"]
                    .as_array()
                    .and_then(|rows| rows.iter().find(|r| r["id"] == json!(routine())))
                    .ok_or_else(|| issue("setup", "no pause switch on the phone"))?;
                Some(row["revision"].clone())
            } else {
                None
            };
            let mut action = |message: serde_json::Value| {
                let text = message.to_string();
                if !tab::act(desk, &text) {
                    return Err(issue("press", format!("phone rejected {verb:?}: {}", tab::declined(&text))));
                }
                Ok(())
            };
            let open = json!({"action":"open","thread":target});
            if !matches!(verb, PhoneNew | PhoneOpen | PhoneRoutine | PhonePause) {
                action(open.clone())?;
            }
            let edit = json!({"action":"edit","thread":target,"text":step.words()});
            if matches!(verb, PhoneSend | PhoneSteer) {
                action(edit.clone())?;
            }
            action(match verb {
                PhoneNew => json!({"action":"new"}),
                PhoneOpen => open,
                PhoneEdit => edit,
                PhoneSend => json!({"action":"send","thread":target,"text":step.words()}),
                PhoneSteer => json!({"action":"steer","thread":target,"text":step.words()}),
                PhoneChoose => json!({"action":"choose","thread":target,"ask":ask(),"index":0}),
                PhonePicks => json!({"action":"picks","thread":target,"ask":ask(),"picks":[1]}),
                PhoneAside => json!({"action":"aside","thread":target,"asks":[ask()],"aside":true}),
                PhoneStop => json!({"action":"stop","thread":target}),
                PhonePlan => json!({"action":"plan","act":slot.plan}),
                PhoneOlder => json!({"action":"older","thread":target}),
                PhoneRoutine => json!({"action":"routine","text":format!("Every 12 hours say {name}")}),
                PhonePause => json!({"action":"pause", "routine":routine(), "revision":revision, "paused":true}),
                _ => unreachable!(),
            })?;
            actor.flush("")?;
            // It waits, and nobody hears of it.
            if verb == PhoneAside && actor.presses[before..].contains(&(home, Answer)) {
                return Err(issue("press", "what was put aside was answered"));
            }
            let sent = match verb {
                PhoneSend | PhoneSteer => Some(Say),
                PhoneChoose | PhonePicks => Some(Answer),
                PhoneStop => Some(Stop),
                PhonePlan => Some(PlanBegin),
                PhoneRoutine => Some(RoutinePut),
                PhonePause => Some(RoutinePause),
                _ => None,
            };
            if sent.is_some_and(|v| !actor.presses[before..].contains(&(home, v))) {
                return Err(issue("press", format!("{verb:?} did not reach its host link")));
            }
            return Ok(Receipt::Window);
        }
    }
    actor.flush("")?;
    if !actor.presses[before..].contains(&(home, verb)) {
        return Err(issue("press", format!("{verb:?} did not reach its host link")));
    }
    Ok(Receipt::Window)
}
