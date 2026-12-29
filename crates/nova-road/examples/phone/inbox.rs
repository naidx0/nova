//! Only the short picture walk asks for this. No server is connected and there is nowhere to send a letter.
use super::*;

pub(super) const TURNS: [(&str, &str, &str); 4] = [
    ("Offline charts", "Rebuild the coast tiles", "ask make offline-charts"),
    ("Tide alerts", "Check tide warnings", "fail No tide readings for the north pier."),
    ("Journey planner", "Pick a route", "choose Which route first? Fastest, Fewest changes"),
    ("Watch face", "Preview the new dial", "fail The small dial is missing an icon."),
];

type Note = (u32, &'static str, &'static str, &'static str);

const MAIL: &[Note] = &[
    (3, "Dock office", "New gate for the island ferry", "The last sailing now leaves from pier 4."),
    (12, "Design", "Night palette", "The new indigo passes the contrast check on every chart."),
    (41, "Tide station", "Spring tide forecast", "High water is expected just after sunrise."),
    (93, "Port authority", "East channel reopened", "Regular service resumes this afternoon."),
    (156, "Builds", "Watch build ready", "The dial now follows the local time zone."),
    (280, "Operations", "Weekend timetable", "The new sailing times have arrived."),
];

const ISSUES: &[Note] = &[
    (7, "MAP-42", "Labels overlap at the quay", "Two pier names touch when the map is zoomed out."),
    (24, "TRIP-9", "Keep the last route offline", "The journey should remain visible in the tunnel."),
    (68, "MAP-38", "Show depth in metres", "Use the units selected in Settings."),
    (124, "PORT-6", "Announce gate changes", "Read the new gate aloud when VoiceOver is on."),
];

async fn start(owner: &mut Window, name: &str, prompt: &str) -> Trial<()> {
    let id = owner.desk.new_tab(nova_desk::Strip::Agent);
    let pick = owner.desk.pick_of(id);
    owner.desk.start(id, conversation(pick), name);
    owner
        .until(|w| w.desk.thing(id).is_some_and(|it| it.rev > 0 && it.name == name))
        .await
        .map_err(|_| "make inbox session")?;
    owner.say(id, prompt).map_err(|_| "begin inbox turn")?;
    owner
        .until(|w| {
            !w.desk.questions(id).is_empty() || w.desk.decisions().any(|it| it.is_about(id) && it.source == "trouble")
        })
        .await
        .map_err(|_| "wait for agent question or failure")?;
    Ok(())
}

pub(super) async fn fill(folder: &Path) -> Trial<()> {
    let mut owner = Window::new(nova_link::Local::of(folder)?, Saved::new(), 34);
    owner.until(|w| w.listed && w.here() && w.agents).await.map_err(|_| "owner list")?;
    for (name, prompt, _) in TURNS {
        start(&mut owner, name, prompt).await?;
    }
    for (name, rows) in [("mail", MAIL), ("linear", ISSUES)] {
        let file = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer(file.as_file(), rows)?;
        file.persist(folder.join(format!("pretend-{name}.json")))?;
    }
    owner.until(|w| w.desk.came_in().len() == MAIL.len() + ISSUES.len()).await.map_err(|_| "receive news")?;
    // In Nova acknowledging a letter moves it to Done. Read the oldest two from the other window.
    let read: Vec<_> = owner.desk.came_in().iter().rev().take(2).map(|it| (it.id, it.rev)).collect();
    for (id, _) in &read {
        owner.desk.decide(*id, 0);
    }
    owner
        .until(|w| {
            read.iter().all(|(id, rev)| {
                w.desk
                    .decision(*id)
                    .is_some_and(|it| it.rev > *rev && matches!(it.state, nova_model::Decided::Chosen { .. }))
            })
        })
        .await
        .map_err(|_| "acknowledge letters")?;
    Ok(())
}
