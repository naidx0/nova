//! `choices <agent> <model or -> <asks, auto or all> <folder> <task> [no]`: one tiny task for the real program, started as Nova
//! starts it. It says who asked for what, and says yes to it, or no. What the person allowed in the settings of that program is
//! not asked about, so take what is not among it. Costs a little of the plan that is signed in.

use nova_agents::{Agent, Event, Start, Tell};
use nova_model::{Answer, Pick, Rights, Why};
use std::{path::PathBuf, time::Duration};

fn main() {
    let run = async { tokio::time::timeout(Duration::from_secs(240), run()).await.expect("over in four minutes") };
    tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("threads").block_on(run);
}

async fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [name, model, rights, folder, task, no @ ..] = &args[..] else {
        panic!("choices <agent> <model or -> <rights> <folder> <task> [no]")
    };
    let answer = if no.is_empty() { Answer::Allow } else { Answer::Deny };
    let home = std::env::var("HOME").expect("a home");
    let all = nova_agents::agents(vec![]);
    let agent: &dyn Agent = &**all.iter().find(|it| it.name() == name).expect("a known agent");
    let rights: Rights = serde_json::from_value(rights.as_str().into()).expect("a right");
    let is = nova_agents::told(agent, rights, false);
    println!("{name} {rights:?}, told {is:?}, own check {}", agent.holds(Rights::Auto));
    let pick = Pick { agent: name.clone(), model: Some(model.clone()).filter(|it| it != "-"), effort: None };
    let start = Start {
        folder: PathBuf::from(folder),
        pick: pick.clone(),
        resume: None,
        switched: false,
        about: String::new(),
        skills: Default::default(),
        tools: None,
        guarded: false,
        others: false,
        rights: is,
        offers: false,
    };
    let mut session = agent.start(start).await;
    let say = Tell::Say { key: "1".into(), text: task.clone(), files: vec![], pick };
    // One that is gone already says why below.
    _ = session.tell.send(say).await;
    let mut said = String::new();
    while let Some(event) = session.events.recv().await {
        match event {
            Event::Ready { model, .. } => println!("  model {model:?}"),
            Event::Words { more, .. } => said.push_str(&more),
            Event::Note(words) => println!("  note {words}"),
            Event::Ask { key, kind, text, why, .. } => {
                println!("  ASKS {text} {kind:?} ({why})");
                session.tell.send(Tell::Answer { key, answer: answer.clone() }).await.expect("it listens");
            }
            // Only the folder that was made for it is its business. Leaving here ends the program.
            Event::Call { call, .. } if call.target.contains(&home) => {
                return println!("  stopped, it looks elsewhere: {:?} {}", call.tool, call.target);
            }
            Event::Call { call, .. } if call.took.is_some() => {
                println!("  {:?} {} {:?} {}", call.tool, call.target, call.state, call.result);
            }
            Event::Ended(_, why) if why != Why::CutOff => return println!("  says {said}\n  end {why:?}"),
            Event::Gone(why) => return println!("  gone {why:?}"),
            _ => {}
        }
    }
}
