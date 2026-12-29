//! A second isolated computer, reached through the same loopback relay as the first one.
use super::*;
use nova_model::{Mark, ThingId, WorkspaceId};
use std::path::PathBuf;

pub(super) struct Laptop {
    pub device: Device,
    pub folder: PathBuf,
    _host: Within,
    _room: tempfile::TempDir,
}

impl Laptop {
    pub async fn new(url: &str, plays: &Value) -> Trial<Self> {
        let device = online(url).await?;
        let room = tempfile::tempdir()?;
        let folder = nova_model::files::real(room.path())?;
        let host = computer(&folder, "Laptop", true, &device, plays)?;
        let mut owner = Window::new(nova_link::Local::of(&folder)?, Saved::new(), 35);
        owner.until(|w| w.here() && w.listed && w.agents).await.map_err(|_| "open laptop")?;
        Ok(Self { device, folder, _host: host, _room: room })
    }
}

pub(super) fn scripts(plays: &mut Value) {
    plays[report::PROMPT] = report::report().into();
    // Studio and Laptop report separate weeks. Identical reset times would mean one shared plan.
    for (prompt, play) in [
        (
            "Check the harbour lights",
            "used 10080 94 360\nsay All six lights respond. The beacon is ready for a separate check.",
        ),
        ("Trace the shortest route", "run cargo test --test routes ## Compare footpaths\nwait"),
        ("Group nearby pins", "say Nearby stops now share one marker until you zoom in."),
        ("Validate the tile cache", "fail Two tiles are missing from the offline map."),
        ("Check the signal threshold", "say The alert now waits for three weak readings in a row."),
        ("Measure delivery time", "run cargo test --test delivery ## Measure delivery times\nwait"),
        ("Test retries on a slow link", "fail The final retry arrived after the connection closed."),
        ("Quiet the arrival chime", "used 10080 39 5760\nsay Arrival sounds now respect Silent Mode."),
    ] {
        plays[prompt] = play.into();
    }
}

async fn project(w: &mut Window, folder: &Path, name: &str) -> Trial<WorkspaceId> {
    let path = folder.join(name);
    std::fs::create_dir_all(&path)?;
    let id = w.desk.make_project(0, name, Some(path.display().to_string()));
    w.until(|w| w.desk.project(id).is_some_and(|p| p.name == name)).await.map_err(|_| "create project")?;
    Ok(id)
}

async fn turn(w: &mut Window, id: ThingId, prompt: &str) -> Trial<()> {
    w.say(id, prompt).map_err(|_| "start project work")?;
    w.until(|w| {
        w.desk.thing(id).is_some_and(|it| match prompt {
            "Refresh the map" => it.mark == Mark::Asks && !w.desk.questions(id).is_empty(),
            "Check the ferry times" | "Trace the shortest route" | "Measure delivery time" => {
                matches!(it.mark, Mark::Working { .. })
            }
            "Validate the tile cache" | "Test retries on a slow link" => it.mark == Mark::Stopped,
            _ => matches!(it.mark, Mark::Fresh | Mark::Seen),
        })
    })
    .await
    .map_err(|_| "project session state")?;
    Ok(())
}

async fn work(w: &mut Window, project: WorkspaceId, jobs: &[(&str, &str)]) -> Trial<()> {
    for &(name, prompt) in jobs {
        let id = w.desk.new_tab(nova_desk::Strip::Agent);
        w.desk.choose_project(id, project);
        let pick = w.desk.pick_of(id);
        w.desk.start(id, conversation(pick), name);
        w.until(|w| w.desk.thing(id).is_some_and(|it| it.rev > 0 && it.workspace == project))
            .await
            .map_err(|_| "place project session")?;
        turn(w, id, prompt).await?;
    }
    Ok(())
}

async fn studio(folder: &Path, lights: ThingId) -> Trial<()> {
    let mut w = Window::new(nova_link::Local::of(folder)?, Saved::new(), 36);
    w.until(|w| w.listed && w.here() && w.agents).await.map_err(|_| "studio list")?;
    let harbour = project(&mut w, folder, "Harbour").await?;
    w.desk.move_to(lights, harbour);
    w.open(lights).await.map_err(|_| "original conversation")?;
    turn(&mut w, lights, "Check the harbour lights").await?;
    let atlas = project(&mut w, folder, "Atlas").await?;
    work(
        &mut w,
        atlas,
        &[
            ("Marker clustering", "Group nearby pins"),
            ("Offline tile cache", "Validate the tile cache"),
            ("Footpath routing", "Trace the shortest route"),
            ("Departure board", "Check the ferry times"),
        ],
    )
    .await?;
    work(
        &mut w,
        harbour,
        &[
            ("Dock colours", "Brighten the pier labels"),
            (report::TITLE, report::PROMPT),
            ("Harbour map", "Refresh the map"),
        ],
    )
    .await
}

async fn laptop(folder: &Path) -> Trial<()> {
    let mut w = Window::new(nova_link::Local::of(folder)?, Saved::new(), 37);
    w.until(|w| w.listed && w.here() && w.agents).await.map_err(|_| "laptop list")?;
    let signal = project(&mut w, folder, "Signal").await?;
    work(
        &mut w,
        signal,
        &[
            ("Arrival chime", "Quiet the arrival chime"),
            ("Weak signal alert", "Check the signal threshold"),
            ("Retry delays", "Test retries on a slow link"),
            ("Delivery receipts", "Measure delivery time"),
        ],
    )
    .await
}

pub(super) async fn fill(folder: &Path, lights: ThingId, second: &Laptop) -> Trial<()> {
    tokio::try_join!(studio(folder, lights), laptop(&second.folder))?;
    Ok(())
}
