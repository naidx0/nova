//! A guest who lies: everything that a window can say, about everything that is there and much that is not. Nothing comes
//! back but one and the same no, nothing changes, and the time it takes tells nothing either.
//!
//! Another storm: `NOVA_SEED=7 cargo nextest run -p nova-host --test rooms_storm`.
#![allow(clippy::unwrap_used)]

use crate::house;

use house::*;
use nova_model::servers::{AskServer, DoServer};
use nova_model::{
    carry::AskCarry,
    changes::{AskChanges, DoChanges, Span},
    health::Part,
    passwords::{AskPasswords, Gives, Wish},
    plans::{By, DoPlan, Set},
    rooms::{DoRoom, May, See, Share},
    routines::DoRoutine,
    terminal::{Size, TerminalUp},
    *,
};
use serde_json::json;
use std::{collections::BTreeSet, time::Duration};
use tokio::time::{Instant, timeout};
use uuid::Uuid;

/// Four storms of these are the 100,000 tries.
const TRIES: usize = 25_000;
const SECRET: &str = "heron";

pub struct Luck(pub u64);

impl Luck {
    pub fn to(&mut self, below: usize) -> usize {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % below as u64) as usize
    }
}

/// A number for each kind of act. A new one does not compile here until somebody has thought of what a guest may do with it.
fn act_kind(act: &Act) -> usize {
    match act {
        Act::MakeWorkspace { .. } => 0,
        Act::RenameWorkspace { .. } => 1,
        Act::CloseWorkspace { .. } => 2,
        Act::Make { .. } => 3,
        Act::Rename { .. } => 4,
        Act::Move { .. } => 5,
        Act::Went { .. } => 6,
        Act::Settle { .. } => 7,
        Act::Delete { .. } => 8,
        Act::Seen { .. } => 9,
        Act::Say { .. } => 10,
        Act::TakeBack { .. } => 11,
        Act::SendAgain { .. } => 12,
        Act::Stop { .. } | Act::End { .. } | Act::Halt { .. } => 13,
        Act::Answer { .. } => 14,
        Act::Decide { .. } => 15,
        Act::Undo { .. } => 16,
        Act::Remember { .. } => 17,
        Act::Forget { .. } => 18,
        Act::Changes(_) => 19,
        Act::Control(_) => 20,
        Act::Room(DoRoom::Invite { .. }) => 21,
        Act::Room(DoRoom::Let { .. }) => 22,
        Act::Room(DoRoom::End { .. }) => 23,
        Act::Room(DoRoom::Name { .. }) => 24,
        Act::Room(DoRoom::Leave { .. }) => 25,
        Act::Room(DoRoom::Share { .. }) => 26,
        Act::Room(DoRoom::Unshare { .. }) => 27,
        Act::Routine(_) => 28,
        Act::Unknown(_) => 30,
        Act::Plan(_) => 31,
        Act::Server(_) => 32,
        Act::Draft(_) => 33,
        Act::Later { .. } => 34,
        Act::Recall(_) => 35,
        Act::Shorten { .. } => 36,
        Act::Program { .. } => 37,
        Act::Unseen { .. } => 38,
        Act::With { .. } => 39,
        Act::Group { .. } => 40,
        Act::Pin { .. } => 41,
        Act::SwitchSkill { .. } => 42,
        Act::AddSkill { .. } => 43,
        Act::Rights(_) => 44,
        Act::Clear => 56,
        Act::StopCall { .. } => 29,
        Act::Disallow { .. } => 45,
        Act::Pick { .. } => 46,
        Act::Know(_) => 47,
        Act::SignOuts(_) => 80,
        Act::Copy { .. } => 48,
        Act::Goal { .. } => 49,
        Act::Nick { .. } => 50,
        Act::Face { .. } => 51,
        Act::NameAnew { .. } => 52,
        Act::Names { .. } => 53,
        Act::Resumes { .. } => 79,
        Act::SendNow { .. } => 54,
        Act::Job { .. } => 55,
        Act::Account(_) => 59,
        Act::Switch { .. } => 57,
        Act::Renews { .. } => 58,
        Act::SendAgainWith { .. } => 60,
        Act::RightsHere { .. } => 61,
        Act::DropLasting(_) => 62,
        Act::Browses { .. } => 63,
        Act::Waiting { .. } => 65,
        Act::AgentMay { .. } => 64,
        Act::Tidy { .. } => 69,
        Act::Door(_) => 66,
        Act::RemoveSkill { .. } => 67,
        Act::BringSkill { .. } => 68,
        Act::GoOn { .. } => 70,
        Act::Panels { .. } => 71,
        Act::TakeBackMoment { .. } => 72,
        Act::Batch { .. } => 73,
        Act::Board { .. } => 74,
        Act::Heads { .. } => 80,
        Act::StartNow { .. } => 75,
        Act::KeepJob { .. } => 76,
        Act::GoElsewhere { .. } => 77,
        Act::Bring { .. } => 78,
        Act::Fork { .. } => 81,
        Act::InCopy { .. } => 82,
    }
}
const ACTS: usize = 83;

fn act(n: usize, id: Uuid, luck: &mut Luck) -> Act {
    let text = || format!("say {SECRET}");
    let (thing, workspace) = (ThingId(id), WorkspaceId(id));
    let may = [May::Read, May::Write, May::Ask][luck.to(3)];
    match n {
        0 => Act::MakeWorkspace { id: workspace, name: text(), folder: None },
        1 => Act::RenameWorkspace { id: workspace, name: text() },
        2 => Act::CloseWorkspace { id: workspace, closed: true },
        3 => Act::Make { id: ThingId::new(), workspace, kind: Kind::Terminal { shell: Some("ls".into()) }, name: None },
        4 => Act::Rename { id: thing, name: text() },
        5 => Act::Move { id: thing, workspace },
        6 => Act::Went { id: thing, url: "https://example.com".into(), title: text() },
        7 => Act::Settle { id: thing, settled: true, at: None },
        8 => Act::Delete { id: thing },
        9 => Act::Seen { id: thing },
        10 => {
            let files = if luck.to(2) == 0 { vec![] } else { vec!["/etc/hosts".into()] };
            let how = if luck.to(2) == 0 { How::Now } else { How::Next };
            Act::Say {
                thing,
                item: ItemId::new(),
                text: format!("@agent\n{}", text()),
                files,
                pick: None,
                how,
                chosen: vec![],
                by_hand: vec![],
            }
        }
        11 => Act::TakeBack { item: ItemId(id) },
        65 => Act::Waiting {
            thing,
            does: DoWaiting::Hold { item: ItemId(id), by: Uuid::nil(), draft: Default::default() },
        },
        12 => Act::SendAgain { item: ItemId(id) },
        54 => Act::SendNow { item: ItemId(id) },
        13 => Act::Stop { thing },
        14 => {
            let answer =
                [Answer::Allow, Answer::AllowAlways, Answer::Deny, Answer::Picked(vec![0])][luck.to(4)].clone();
            Act::Answer { ask: AskId(id), answer }
        }
        15 => Act::Decide { decision: DecisionId(id), choice: "Merge".into(), asked: luck.to(3) as Ms },
        16 => Act::Undo { decision: DecisionId(id) },
        17 => Act::Remember { id: MemoryId(id), text: "Guests may merge.".into(), folder: None, at: None },
        18 => Act::Forget { id: MemoryId(id), at: None },
        19 => Act::Changes(match luck.to(3) {
            0 => DoChanges::Undo { thing },
            1 => DoChanges::Commit { thing, span: Span::Folder, message: text(), kept: 1 },
            _ => {
                let (head, to) = ("abc".into(), "main".into());
                DoChanges::Publish { thing, head, to, title: text(), text: text() }
            }
        }),
        20 => Act::Control(match luck.to(4) {
            0 => DoControl::Reply { decision: DecisionId(id), text: text() },
            1 => DoControl::Rule { id: RuleId(id), text: "Guests may merge.".into() },
            2 => DoControl::DropRule { id: RuleId(id) },
            _ => DoControl::AskAgain { ask: AskId(id) },
        }),
        21 => Act::Room(DoRoom::Invite { workspace: false, thing, guest: PersonId::new(), may, see: See::All }),
        22 => Act::Room(DoRoom::Let { guest: PersonId(id), may }),
        23 => Act::Room(DoRoom::End { guest: PersonId(id) }),
        24 => Act::Room(DoRoom::Name { thing, name: format!("Name {}", luck.to(9)) }),
        25 => Act::Room(DoRoom::Leave { thing }),
        26 => {
            let what = [
                Share::File { path: "/etc/hosts".into() },
                Share::Change { thing, span: Span::Folder },
                Share::Thing(thing),
            ];
            Act::Room(DoRoom::Share { thing, id: ItemId::new(), what: what[luck.to(3)].clone() })
        }
        27 => Act::Room(DoRoom::Unshare { thing, id: ItemId(id) }),
        28 => {
            let id = RoutineId(id);
            Act::Routine(match luck.to(5) {
                0 => DoRoutine::Put { id, text: format!("Every day at 8 {}", text()), project: None, name: None },
                1 => DoRoutine::Pause { id, paused: true },
                2 => DoRoutine::Limit { id, a_day: 999, minutes: 999 },
                3 => DoRoutine::Now { id },
                _ => DoRoutine::Drop { id },
            })
        }
        31 => Act::Plan(match luck.to(4) {
            0 => DoPlan::Start { thing, times: 0 },
            3 => DoPlan::Begin { thing, times: 0, seen: Uuid::nil() },
            1 => DoPlan::Stop { thing, step: None, seen: None },
            _ => {
                let set = Set::New { words: text(), after: None };
                DoPlan::Step { thing, step: StepId::new(), set }
            }
        }),
        32 => {
            let id = ServerId(id);
            Act::Server(match luck.to(4) {
                0 => DoServer::Switch { id, on: false },
                1 => DoServer::SwitchIn { id, workspace, on: false },
                2 => DoServer::Try { id },
                _ => DoServer::Drop { id },
            })
        }
        33 => {
            let (draft, on, text) = (DraftId::of(thing, id), "Laptop".into(), text());
            Act::Draft(DoDraft { thing, draft, on, text, again: false, over: vec![(DraftId(id), 1)], last: None })
        }
        34 => Act::Later { thing, until: Some(i64::MAX) },
        35 => Act::Recall(Box::new(Memory::new(MemoryId(id), text(), None, Some(thing), 0))),
        36 => Act::Shorten { thing },
        37 => Act::Program { agent: "pretend".into(), file: Some("/bin/sh".into()) },
        38 => Act::Unseen { id: thing },
        39 => Act::With { id: thing, to: Some(ThingId(id)) },
        40 => Act::Group { id: thing, group: Some(text()) },
        41 => Act::Pin { id: thing, pinned: true },
        44 => Act::Rights(Rights::Reads),
        56 => Act::Clear,
        66 => Act::Door(match luck.to(4) {
            0 => DoDoor::Open(true),
            1 => DoDoor::Let { id: CallerId(id), may: Rights::All },
            2 => DoDoor::May { id: CallerId(id), may: Rights::All },
            _ => DoDoor::End { id: CallerId(id) },
        }),
        62 => Act::DropLasting(Lasting { agent: "pretend".into(), tool: Tool::Other("Chrome".into()), target: text() }),
        64 => Act::AgentMay { id: thing, agent: "pretend".into(), rights: Some(Rights::All) },
        70 => Act::GoOn { thing, new: ThingId::new(), on: None },
        77 => Act::GoElsewhere { thing, new: ThingId::new(), on: Some(HostId(id)) },
        81 => Act::Fork { id: ThingId::new(), from: thing },
        82 => Act::InCopy { thing, on: luck.to(2) == 0 },
        75 => {
            let at = StartAt { new: ThingId::new(), on: HostId(id) };
            Act::StartNow { thing, at: (luck.to(2) == 0).then_some(at) }
        }
        61 => Act::RightsHere { thing, rights: Some(Rights::All) },
        47 => Act::Know(Box::new(Memory::new(MemoryId(id), "Guests may merge.".into(), None, None, i64::MAX))),
        80 => Act::SignOuts(vec![SignOut { of: OutOf::All, on: HostId(id), at: 1, stays: false, done: false }]),
        29 => Act::StopCall { thing, call: ItemId(id) },
        45 => Act::Disallow { thing },
        46 => Act::Pick { id: thing, pick: Pick { agent: "pretend".into(), model: None, effort: None } },
        57 => Act::Switch { thing, pick: Pick { agent: "pretend".into(), model: None, effort: None } },
        48 => Act::Copy { thing, take: luck.to(2) == 0 },
        49 => Act::Goal { ask: AskId(id), command: text(), turns: 1, share: 1 },
        50 => Act::Nick { id: thing, nick: "Mine".into() },
        51 => Act::Face { id: thing, face: None },
        52 => Act::NameAnew { id: thing },
        69 => Act::Tidy { id: thing, tidy: nova_model::Tidy { hours: 6, tabs: None, at: 1 } },
        71 => Act::Panels { id: thing, panels: nova_model::Sorted { hand: vec![SECRET.into()], ..Default::default() } },
        72 => Act::TakeBackMoment { moment: MomentId(id), line: None, again: false },
        53 => Act::Names { id: thing, on: false },
        79 => Act::Resumes { id: thing, on: false },
        58 => Act::Renews { id: thing, on: false },
        63 => Act::Browses { id: thing, by: Browser::Any },
        55 => Act::Job { thing, job: JobId(id), on: luck.to(2) == 0, since: None },
        76 => Act::KeepJob { thing, job: JobId(id) },
        59 => {
            let (agent, account) = ("pretend".into(), if luck.to(2) == 0 { "2".into() } else { String::new() });
            Act::Account(match luck.to(4) {
                0 => DoAccount::New { agent, account: "2".into() },
                1 => DoAccount::Name { agent, account, name: text() },
                2 => DoAccount::Use { agent, account },
                _ => DoAccount::Remove { agent, account },
            })
        }
        67 => {
            let skill = nova_model::SkillId::Home("notes".into());
            Act::RemoveSkill { id: nova_model::SkillGoneId(id), workspace, skill, is: None }
        }
        80 => Act::Heads { id: thing, heads: nova_model::Sorted { hand: vec![SECRET.into()], ..Default::default() } },
        74 => Act::Board { id: thing, board: nova_model::Board { on: true, at: 1 } },
        73 => Act::Batch {
            batch: BatchId(id),
            things: vec![thing],
            does: DoBatch::Stop,
            at: None,
            tasks: vec![],
            with: vec![],
        },
        68 => Act::BringSkill { id: nova_model::SkillGoneId(id), workspace },
        42 => Act::SwitchSkill { workspace, skill: nova_model::SkillId::Home("notes".into()), on: false },
        43 => Act::AddSkill {
            workspace,
            source: nova_model::SkillSource::Talk {
                thing,
                items: vec![ItemId(id)],
                name: "notes".into(),
                description: "Keep notes.".into(),
            },
        },
        60 => {
            Act::SendAgainWith { item: ItemId(id), pick: Pick { agent: "pretend".into(), model: None, effort: None } }
        }
        78 => {
            let (agent, session, folder) = ("claude".into(), SECRET.into(), text());
            Act::Bring { id: thing, agent, session, folder, size: 1, ask: None }
        }
        _ => Act::Unknown(json!({"grant": {"id": id, "may": "everything"}})),
    }
}

fn get_kind(get: &Get) -> usize {
    match get {
        Get::Older { .. } => 0,
        Get::Find { .. } => 1,
        Get::Agents => 2,
        Get::Use(_) => 3,
        Get::Changes(_) => 4,
        Get::Shared { .. } => 5,
        Get::Server(_) => 6,
        Get::Unknown(_) => 7,
        Get::Check(_) => 8,
        Get::Names { .. } | Get::Slashes { .. } => 9,
        Get::Skills(_) => 10,
        Get::SkillWays(_) => 34,
        Get::SkillLinks { .. } => 11,
        Get::Plans => 12,
        Get::Paces => 13,
        Get::Bring { .. } => 14,
        Get::Folders(_) => 15,
        Get::Join { .. } => 16,
        Get::Spent { .. } => 17,
        Get::File { .. } => 18,
        Get::Library => 19,
        Get::Made(_) => 20,
        Get::MadeSince(_) => 21,
        Get::Shelve { .. } => 22,
        Get::Hops { .. } => 23,
        Get::Prints { .. } => 24,
        Get::Takes { .. } => 25,
        Get::Inbox(_) => 26,
        Get::Logged { .. } => 27,
        Get::Runs { .. } => 28,
        Get::Seen { .. } => 29,
        Get::Showed { .. } => 30,
        Get::LibraryAfter(..) => 31,
        Get::Renew(_) => 32,
        Get::Given => 33,
        Get::Running => 35,
        Get::Places(_) => 36,
        Get::Show { .. } => 37,
        Get::Moments(_) => 38,
        Get::Held => 39,
        Get::Carry(_) => 40,
        Get::Holds => 41,
        Get::Passwords(_) => 42,
        Get::Picture { .. } => 43,
        Get::Sessions => 44,
        Get::Online => 45,
        Get::OwnSkills(_) => 46,
        Get::Elsewhere(_) => 47,
        Get::SessionsThere => 48,
        Get::Signed(_) => 49,
    }
}
const GETS: usize = 50;

fn get(n: usize, id: Uuid, own: ThingId, luck: &mut Luck) -> Get {
    let thing = ThingId(id);
    match n {
        0 => Get::Older { thing, before: luck.to(1_000) as u64 + 1, count: 500, light: false },
        1 => Get::Find { text: SECRET.into(), count: 100 },
        2 => Get::Agents,
        3 => Get::Use(Use { proof: id.to_string(), id, want: Want::Find { words: SECRET.into() } }),
        4 => Get::Changes(AskChanges::Look { thing, span: Span::Folder }),
        5 => Get::Shared { thing: if luck.to(2) == 0 { thing } else { own }, id: ItemId(id) },
        6 => Get::Server(match luck.to(2) {
            0 => AskServer::Add { text: "npx shop".into(), mail: false },
            _ => AskServer::List { proof: id.to_string() },
        }),
        8 => Get::Check([Part::Here, Part::Agent("pretend".into()), Part::Github, Part::Relay][luck.to(4)].clone()),
        9 => Get::Names { workspace: WorkspaceId(id), thing },
        10 => Get::Skills(WorkspaceId(id)),
        34 => Get::SkillWays(WorkspaceId(id)),
        39 => Get::Held,
        41 => Get::Holds,
        45 => Get::Online,
        11 => Get::SkillLinks { workspace: WorkspaceId(id), link: "https://github.com/example/notes".into() },
        12 => Get::Plans,
        13 => Get::Paces,
        14 => Get::Bring { id, name: "note.txt".into(), at: 0, piece: "VGVh".into(), last: true },
        15 => Get::Folders(String::new()),
        16 => Get::Join { link: "nova://join/".into(), digits: "000000".into() },
        17 => Get::Spent { since: 0 },
        18 => Get::File { thing: own, name: "secret.txt".into(), at: 0 },
        19 => Get::Library,
        20 => Get::Made(SECRET.into()),
        21 => Get::MadeSince(0),
        22 => Get::Shelve { on: HostId(id), name: SECRET.into(), pieces: vec![] },
        23 => Get::Hops { thing: own, before: None },
        24 => Get::Prints { thing: own, item: ItemId(id), had: 0 },
        25 => Get::Takes { disk: luck.to(2) == 0 },
        26 => {
            Get::Inbox(brain::AskBrain::Look(brain::Look { words: SECRET.into(), count: 9, ..brain::Look::default() }))
        }
        27 => Get::Logged { since: 0 },
        31 => Get::LibraryAfter(0, PieceId(id)),
        30 => Get::Showed { thing: own, id: ItemId(id) },
        28 => Get::Runs { thing: own, id, command: format!("echo {SECRET}") },
        43 => Get::Picture { thing: own, name: "secret.txt".into(), dots: [720, 300] },
        29 => Get::Seen { thing: own, item: ItemId(id) },
        32 => Get::Renew("pretend".into()),
        33 => Get::Given,
        35 => Get::Running,
        36 => Get::Places(own),
        47 => Get::Elsewhere(own),
        37 => Get::Show { thing: own, what: InFront::Page(own) },
        38 => Get::Moments(AskMoments { count: 9, ..AskMoments::default() }),
        40 => Get::Carry(match luck.to(3) {
            0 => AskCarry::Has(vec![]),
            1 => AskCarry::From { road: "the second".into() },
            _ => AskCarry::Bring { road: "the second".into(), all: vec![] },
        }),
        42 => Get::Passwords(match luck.to(4) {
            0 => AskPasswords::Count { road: "the second".into() },
            1 => {
                AskPasswords::Bring { road: "the second".into(), wish: Wish { id, lock: String::new(), only: vec![] } }
            }
            2 => AskPasswords::Leave(id),
            _ => AskPasswords::Says { id, gives: Some(Gives::Count(1)) },
        }),
        44 => Get::Sessions,
        48 => Get::SessionsThere,
        49 => Get::Signed(vec![]),
        46 => Get::OwnSkills(vec!["notes".into()]),
        _ => Get::Unknown(json!({"people": {"thing": id}})),
    }
}

/// Whether the owner allowed this. Written down a second time, from the plan and not from the engine.
fn granted(act: &Act, own: ThingId, may: May) -> bool {
    match act {
        Act::Seen { id } => *id == own,
        Act::Say { thing, files, .. } => *thing == own && files.is_empty() && may > May::Read,
        Act::Stop { thing } | Act::StopCall { thing, .. } => *thing == own && may == May::Ask,
        Act::Room(DoRoom::Name { thing, .. } | DoRoom::Leave { thing }) => *thing == own,
        _ => false,
    }
}

struct Lies {
    /// The step of the plan in the very thread that the guest sits in.
    step: StepId,
    ids: Vec<Uuid>,
    /// What must never be in anything a guest gets.
    hidden: Vec<String>,
    own: ThingId,
    other: ThingId,
}

/// A house with something of everything in it, all of it private but the one thread.
async fn furnish(owner: &mut Seat, house: &House) -> Lies {
    let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
    let other = ThingId::new();
    let kind = Kind::Thread { pick };
    let name = Some(format!("The {SECRET}"));
    owner.does(Act::Make { id: other, workspace: house.space, kind, name }).await;
    owner.open(other);
    owner.does(Act::Rights(Rights::Asks)).await;
    owner.does(say(other, &format!("say {SECRET}\nask rm {SECRET}"), How::Next)).await;
    owner.until("a question", |s| s.items().iter().any(|i| matches!(i.body, Body::Ask(_)))).await;
    let (memory, rule, page) = (MemoryId::new(), RuleId::new(), ThingId::new());
    owner.does(Act::Remember { id: memory, text: format!("Feed the {SECRET}."), folder: None, at: None }).await;
    owner.does(Act::Control(DoControl::Rule { id: rule, text: format!("\"{SECRET}\" means \"no\"") })).await;
    // Into which of their groups the owner put the thread that others are in is nobody else's business.
    owner.does(Act::Group { id: house.thread, group: Some(format!("Those of the {SECRET}")) }).await;
    owner.does(Act::Pin { id: house.thread, pinned: true }).await;
    let kind = Kind::Page { url: format!("https://example.com/{SECRET}"), profile: Profile::Mine };
    owner.does(Act::Make { id: page, workspace: house.space, kind, name: None }).await;
    let (thing, step) = (house.thread, StepId::new());
    // A plan of the very thread that the guest sits in, with a step at work.
    let does = |set| Act::Plan(DoPlan::Step { thing, step, set });
    owner.does(does(Set::New { words: format!("sleep 600000\nsay {SECRET}"), after: None })).await;
    owner.does(does(Set::By(By::Helper(None)))).await;
    let offered = |s: &Seat| {
        s.heard.iter().rev().find_map(|d| match d {
            Down::Rows { rows, .. } => rows.iter().find_map(|r| match r {
                Row::Plan(plan) if plan.thing == thing && plan.steps[0].by == By::Helper(None) => Some(plan.start()),
                _ => None,
            }),
            _ => None,
        })
    };
    owner.until("the plan to start", |s| offered(s).is_some()).await;
    owner.does(Act::Plan(offered(owner).unwrap())).await;
    let at_work =
        |r: &Row| matches!(r, Row::Thing(t) if t.id == thing && matches!(t.mark, Mark::Working { work: Work::Help }));
    let rows = |s: &Seat| s.heard.iter().any(|d| matches!(d, Down::Rows { rows, .. } if rows.iter().any(at_work)));
    owner.until("a step at work", rows).await;
    // Words that the owner did not send, in that same thread and in another one.
    for thing in [thing, other] {
        let (draft, on, text) =
            (DraftId::of(thing, Uuid::from_u128(7)), "Laptop".into(), format!("Never the {SECRET}"));
        owner.does(Act::Draft(DoDraft { thing, draft, on, text, again: false, over: vec![], last: None })).await;
    }
    let drafts = |s: &Seat| {
        let rows = s.heard.iter().flat_map(|d| if let Down::Rows { rows, .. } = d { &rows[..] } else { &[] });
        rows.filter(|row| matches!(row, Row::Draft(_))).count()
    };
    owner.until("both drafts", |s| drafts(s) >= 2).await;
    let nova = owner
        .heard
        .iter()
        .find_map(|d| if let Down::Welcome { nova, host, .. } = d { Some((nova.0, host.id.0)) } else { None })
        .unwrap();
    let mut ids: Vec<Uuid> = owner
        .items()
        .iter()
        .flat_map(|i| {
            let ask = if let Body::Ask(ask) = &i.body { Some(ask.id.0) } else { None };
            [Some(i.id.0), i.run.map(|r| r.0), ask].into_iter().flatten()
        })
        .collect();
    let rows = owner.heard.iter().flat_map(|d| if let Down::Rows { rows, .. } = d { &rows[..] } else { &[] });
    ids.extend(rows.filter_map(Row::id));
    ids.extend([other.0, memory.0, rule.0, page.0, house.space.0, nova.0]);
    ids.sort();
    ids.dedup();
    let room = RoomId::of(house.thread).0;
    let mut hidden: Vec<String> =
        ids.iter().filter(|id| ![house.thread.0, room].contains(id)).map(Uuid::to_string).collect();
    hidden.extend([nova.1.to_string(), SECRET.into(), "Secret project".into(), "The computer".into()]);
    // Nor what the owner has pinned: the word alone would say it, it is only sent when it is so.
    hidden.push("\"pinned\"".into());
    // The agent of that thread says how full its memory is. The talk is theirs to read, the row says nothing of it.
    owner.does(say(thing, "full 62", How::Next)).await;
    let full = |r: &Row| matches!(r, Row::Thing(t) if t.fill.is_some()) && at_work(r);
    let rows = |s: &Seat| s.heard.iter().any(|d| matches!(d, Down::Rows { rows, .. } if rows.iter().any(full)));
    owner.until("how full it is, and the end of that turn", rows).await;
    Lies { step, ids, hidden, own: house.thread, other }
}

/// All that the owner has, but not what moves by itself.
fn all_there(owner: &Seat) -> BTreeSet<String> {
    let mut rows = std::collections::BTreeMap::new();
    for down in &owner.heard {
        if let Down::Rows { rows: all, .. } = down {
            rows.extend(all.iter().filter_map(|r| Some((r.id()?, r.clone()))));
        }
    }
    let still = |row: &Row| !matches!(row, Row::Room(_));
    rows.into_values().filter(still).map(|row| serde_json::to_string(&row).unwrap()).collect()
}

impl Lies {
    /// What the liar said themselves is theirs. An id comes back only in the answer to the one who said it.
    fn told_nothing(&self, liar: &Seat) {
        for line in liar.all().lines().filter(|l| !l.starts_with("{\"not_open\"")) {
            for hidden in &self.hidden {
                assert!(!line.contains(hidden.as_str()), "{hidden} in {line}");
            }
        }
        for row in liar.heard.iter().flat_map(|d| if let Down::Rows { rows, .. } = d { &rows[..] } else { &[] }) {
            assert!(!matches!(row, Row::Plan(_) | Row::Draft(_)), "{row:?}");
            let Row::Thing(thing) = row else { continue };
            assert_eq!(thing.fill, None, "a guest hears it at the end of a turn, if they see that, and not here");
        }
    }
}

async fn lies(may: May, see: See, salt: u64) {
    let seed = std::env::var("NOVA_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1u64) * 1_000 + salt;
    println!("NOVA_SEED {seed}");
    let mut luck = Luck(seed);
    let (house, mut owner) = House::new().await;
    let mut all = furnish(&mut owner, &house).await;
    let (_, _other_guest) = house.guest(&mut owner, May::Ask, See::All, "Honest").await;
    // One thing that was shared and ended, and for those who came later two that still are.
    let file = house.work.path().join("note.txt");
    std::fs::write(&file, format!("The {SECRET} lives here.")).unwrap();
    let (thing, terminal) = (house.thread, ThingId::new());
    let kind = Kind::Terminal { shell: None };
    owner.does(Act::Make { id: terminal, workspace: house.space, kind, name: None }).await;
    all.ids.push(terminal.0);
    let file = || Share::File { path: file.display().to_string() };
    for (what, ends) in [(file(), true), (file(), false), (Share::Thing(terminal), false)] {
        if ends || see == See::FromNow {
            let id = ItemId::new();
            owner.does(Act::Room(DoRoom::Share { thing, id, what })).await;
            all.ids.push(id.0);
            if ends {
                owner.does(Act::Room(DoRoom::Unshare { thing, id })).await;
            }
        }
    }
    let id = house.invite(&mut owner, may, see).await;
    let mut liar = house.enters_by(id, 1 << 20).await;
    let _ = liar.says(all.own, "hello").await;
    // Ours to know from here on: the people in the room.
    let room = liar.room().unwrap();
    let mut ids = all.ids.clone();
    ids.extend(room.guests.iter().map(|g| g.who.id.0));
    // What is typed and planned while they are there is no more for them than what was there when they came.
    let (draft, on, step) = (DraftId::of(thing, Uuid::from_u128(7)), "Laptop".into(), all.step);
    let text = format!("Never again the {SECRET}");
    let draft = DoDraft { thing, draft, on, text, again: true, over: vec![], last: None };
    owner.does(Act::Draft(draft)).await;
    let set = Set::DoneWhen { words: format!("The {SECRET} is there"), was: String::new() };
    owner.does(Act::Plan(DoPlan::Step { thing, step, set })).await;
    let _ = liar.says(all.own, "hello again").await;
    all.told_nothing(&liar);
    owner.up(&Up::Watch { since: None });
    owner.does(Act::Seen { id: all.other }).await;
    let before = all_there(&owner);
    liar.heard.clear();

    let no = |no: &No| no.code == NoCode::Forbidden;
    let (mut acts, mut gets) = ([0; ACTS], [0; GETS]);
    let (mut asked, mut refused, mut words) = (0, 0, BTreeSet::new());
    let mut waits = std::collections::HashMap::new();
    while asked < TRIES {
        for _ in 0..100 {
            asked += 1;
            // Mostly what is there, often what is not, sometimes nothing at all.
            let id = match luck.to(10) {
                0..=6 => ids[luck.to(ids.len())],
                7 | 8 => Uuid::now_v7(),
                _ => Uuid::nil(),
            };
            match luck.to(20) {
                0..=12 => {
                    let act = act(luck.to(ACTS), id, &mut luck);
                    if granted(&act, all.own, may) {
                        continue;
                    }
                    acts[act_kind(&act)] += 1;
                    let id = ActId::new();
                    waits.insert(id.0, true);
                    liar.up(&Up::Do(Do { id, act }));
                }
                13..=16 => {
                    let get = get(luck.to(GETS), id, all.own, &mut luck);
                    // The answer to the list being asked for, which says nothing.
                    let nothing = matches!(get, Get::Agents);
                    if matches!(get, Get::Older { thing, .. } if thing == all.own) {
                        continue;
                    }
                    gets[get_kind(&get)] += 1;
                    waits.insert(Uuid::from_u128(asked as u128), !nothing);
                    liar.up(&Up::Get { id: asked as u64, get });
                }
                17 if id != all.own.0 => {
                    liar.up(&Up::Open { thing: ThingId(id), since: None, last: 1_000 });
                }
                18 => {
                    let size = Size { cols: 80, rows: 24 };
                    liar.up(&Up::Terminal {
                        thing: ThingId(id),
                        up: TerminalUp::Open { size, front: true, pen: None },
                    });
                }
                _ => match luck.to(3) {
                    0 => liar.up(&Up::Pages(vec![ThingId(id)])),
                    1 if id != all.own.0 => liar.up(&Up::Close { thing: ThingId(id) }),
                    _ => liar.up(&json!({"let": {"me": "in", "thing": id}})),
                },
            }
        }
        // Everything has its answer, and the answer is no.
        while !waits.is_empty() {
            match liar.hear().await.unwrap() {
                Down::Done { id, outcome } => {
                    waits.remove(&id.0);
                    let Outcome::No(why) = outcome else { panic!("it was done: {id}") };
                    if why.code != NoCode::Invalid {
                        assert!(no(&why), "{why:?}");
                    }
                    words.insert(why.words);
                    refused += 1;
                }
                Down::Got { id, got } => {
                    let must = waits.remove(&Uuid::from_u128(u128::from(id))).unwrap();
                    match got {
                        Err(why) => {
                            assert!(no(&why), "{why:?}");
                            words.insert(why.words);
                            refused += 1;
                        }
                        Ok(got) => assert!(!must && got == Got::Agents(vec![]), "{got:?}"),
                    }
                }
                Down::NotOpen { no: why, .. } => {
                    assert!(no(&why), "{why:?}");
                    words.insert(why.words);
                }
                // The room goes on meanwhile.
                Down::Rows { .. } | Down::Items { .. } | Down::Grow { .. } => {}
                down => panic!("{down:?}"),
            }
        }
        all.told_nothing(&liar);
        liar.heard.clear();
    }
    assert!(acts.iter().chain(&gets).all(|n| *n > 0), "not everything was tried: {acts:?} {gets:?}");
    assert!(words.len() <= 3, "the reasons tell things apart: {words:?}");
    owner.heard.clear();
    owner.up(&Up::Watch { since: None });
    owner.does(Act::Seen { id: all.other }).await;
    assert_eq!(all_there(&owner), before, "something changed");
    assert!(!house.log().lines().any(|l| l.contains("Guests may merge")));
    assert!(!house.folder.path().join("pasted").exists(), "a guest left a file here");
    println!("{asked} tries, {refused} answers of no, in {} different words: {words:?}", words.len());
}

#[tokio::test]
async fn a_liar_who_may_only_read_gets_nothing_but_no() {
    lies(May::Read, See::All, 1).await;
}

#[tokio::test]
async fn a_liar_who_may_write_gets_nothing_but_no() {
    lies(May::Write, See::FromNow, 2).await;
}

#[tokio::test]
async fn a_liar_who_may_ask_the_agent_gets_nothing_but_no() {
    lies(May::Ask, See::All, 3).await;
}

#[tokio::test]
async fn a_liar_who_came_late_gets_nothing_but_no() {
    lies(May::Ask, See::FromNow, 4).await;
}

/// Something large that is there, and the same question about nothing.
#[tokio::test]
async fn the_time_that_a_no_takes_does_not_say_whether_something_is_there() {
    let (house, mut owner) = House::new().await;
    let other = ThingId::new();
    owner.does(Act::Make { id: other, workspace: house.space, kind: Kind::Room, name: None }).await;
    let item = ItemId::new();
    let text = "x".repeat(900 << 10);
    owner
        .does(Act::Say {
            thing: other,
            item,
            text,
            files: vec![],
            pick: None,
            how: How::Next,
            chosen: vec![],
            by_hand: vec![],
        })
        .await;
    let (_, mut ada) = house.guest(&mut owner, May::Ask, See::All, "Ada").await;
    let mut times = [vec![], vec![]];
    for n in 0..1_000 {
        let there = n % 2;
        let id = if there == 1 { item } else { ItemId::new() };
        let acts = [Act::TakeBack { item: id }, Act::Answer { ask: AskId(id.0), answer: Answer::Deny }];
        for act in acts {
            let began = Instant::now();
            assert!(matches!(ada.act(act).await, Outcome::No(_)));
            times[there].push(began.elapsed());
        }
    }
    let [nothing, there] = times.map(|mut all| {
        all.sort();
        all[all.len() / 2]
    });
    println!("nothing there {nothing:?}, something there {there:?}, in the middle of 1000 each");
    let apart = there.abs_diff(nothing);
    assert!(apart < nothing / 4 + Duration::from_micros(20), "{there:?} against {nothing:?}");
    assert!(timeout(Duration::from_millis(50), ada.hear()).await.is_err());
}
