//! A window without a picture, for `tools/pair.py`: `at <folder of a running engine>`. It holds no key and has no way of its
//! own: like a real window it asks that engine for everything. One JSON list a line comes in, its number first, and one goes
//! out for each answer and for all that a line says, with the time of this computer in microseconds.
#![forbid(unsafe_code)]
use nova_link::{Local, Road, Stream, connect};
use nova_model::{Act, Get, Up};
use nova_road::{Control, EndpointId, Invitation};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead, Write},
    path::PathBuf,
    time::{Duration, SystemTime},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::mpsc::UnboundedSender,
    time::{Instant, timeout_at},
};

fn emit(it: Value) {
    let mut out = io::stdout().lock();
    if writeln!(out, "{it}").and_then(|()| out.flush()).is_err() {
        std::process::exit(1);
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |it| it.as_micros() as u64)
}

fn bad(why: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, why)
}

/// `Null`: the engine here. Else the other computer with this key.
enum Way {
    Here(Local),
    There(Control, EndpointId),
}

impl Way {
    fn of(folder: &std::path::Path, to: &Value) -> io::Result<Self> {
        Ok(match to.as_str() {
            None => Self::Here(Local::of(folder)?),
            Some(id) => Self::There(Control::of(folder)?, id.parse().map_err(bad)?),
        })
    }

    async fn dial(self) -> io::Result<Box<dyn Stream>> {
        match self {
            Self::Here(it) => it.dial().await,
            Self::There(control, id) => control.road(id).dial().await,
        }
    }
}

/// A line of its own on which exactly these letters go, each as one frame, and all that comes back until then.
async fn raw(way: Way, frames: &Value, ms: u64) -> io::Result<Value> {
    let mut line = way.dial().await?;
    for it in frames.as_array().into_iter().flatten().filter_map(Value::as_str) {
        line.write_all(&(it.len() as u32).to_le_bytes()).await?;
        line.write_all(it.as_bytes()).await?;
    }
    line.flush().await?;
    let (until, mut all, mut open) = (Instant::now() + Duration::from_millis(ms), vec![], true);
    while let Ok(got) = timeout_at(until, line.read_buf(&mut all)).await {
        if !matches!(got, Ok(1..)) {
            open = false;
            break;
        }
    }
    let mut said = vec![];
    let mut rest = &all[..];
    while let Some((head, more)) = rest.split_first_chunk::<4>() {
        let Some((one, more)) = more.split_at_checked(u32::from_le_bytes(*head) as usize) else { break };
        said.push(String::from_utf8_lossy(one).into_owned());
        rest = more;
    }
    Ok(json!({ "said": said, "open": open }))
}

fn offer(it: &Invitation) -> Value {
    json!([it.link(), it.digits()])
}

async fn does(folder: PathBuf, cmd: Vec<Value>) -> io::Result<Value> {
    let control = Control::of(&folder)?;
    let word = |n: usize| cmd.get(n).and_then(Value::as_str).unwrap_or_default();
    let key = |n: usize| word(n).parse::<EndpointId>().map_err(bad);
    Ok(match word(1) {
        "now" => json!(now()),
        "raw" => raw(Way::of(&folder, &cmd[2])?, &cmd[3], cmd[4].as_u64().unwrap_or(1000)).await?,
        "invite" => offer(&control.invite().await?),
        "invite_thread" => offer(&control.invite_thread(serde_json::from_value(cmd[2].clone())?).await?),
        "pair" => json!(control.pair(word(2), word(3)).await?.to_string()),
        "cancel" => json!(control.cancel().await?),
        "devices" => json!(
            control
                .devices()
                .await?
                .iter()
                .map(|it| json!([it.id.to_string(), it.incoming, it.outgoing]))
                .collect::<Vec<_>>()
        ),
        "guests" => json!(control.guests().await?.iter().map(|(id, _)| id.to_string()).collect::<Vec<_>>()),
        "remove" => json!(control.remove(key(2)?).await?),
        // For letters written by hand: they have to be ones that an engine understands, or its no says nothing.
        "knows" => json!(match serde_json::from_value::<Up>(cmd[2].clone())? {
            Up::Do(it) => !matches!(it.act, Act::Unknown(_)),
            Up::Get { get, .. } => !matches!(get, Get::Unknown(_)),
            _ => true,
        }),
        // By a relay or not, and the bytes that went and came. The walk's own door writes it down (`host_by`).
        "way" => {
            let all = std::fs::read_to_string(folder.join("road/ways")).unwrap_or_default();
            let mut lines = all.lines().map(|it| it.split(' ').collect::<Vec<_>>());
            lines.find(|it| it[0] == word(2)).map_or(Value::Null, |it| {
                json!([it[1] == "true", it[2].parse::<u64>().ok(), it[3].parse::<u64>().ok()])
            })
        }
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    })
}

fn watch(road: impl Road, name: String) -> UnboundedSender<Up> {
    let (up, mut down) = connect(road, "walk");
    tokio::spawn(async move {
        while let Some(it) = down.recv().await {
            emit(json!([name, now(), it]));
        }
    });
    up
}

#[tokio::main(worker_threads = 2)]
async fn main() -> io::Result<()> {
    let folder = PathBuf::from(std::env::args_os().nth(1).ok_or(io::ErrorKind::NotFound)?);
    let (post, mut lines) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || io::stdin().lock().lines().map_while(Result::ok).try_for_each(|it| post.send(it)));
    let mut windows = HashMap::new();
    while let Some(line) = lines.recv().await {
        let mut cmd: Vec<Value> = serde_json::from_str(&line)?;
        let name = cmd.get(2).and_then(Value::as_str).unwrap_or_default().to_owned();
        match cmd[1].as_str() {
            Some("open") => {
                let up = match Way::of(&folder, &cmd[3])? {
                    Way::Here(it) => watch(it, name.clone()),
                    Way::There(control, id) => watch(control.road(id), name.clone()),
                };
                windows.insert(name, up);
            }
            Some("close") => drop(windows.remove(&name)),
            Some("up") => {
                let up = windows.get(&name).ok_or(io::ErrorKind::NotFound)?;
                emit(json!(["sent", now(), cmd[0]]));
                for it in cmd.drain(3..) {
                    up.send(serde_json::from_value(it)?).map_err(|_| io::ErrorKind::BrokenPipe)?;
                }
            }
            _ => {
                let folder = folder.clone();
                drop(tokio::spawn(async move {
                    let n = cmd[0].clone();
                    match does(folder, cmd).await {
                        Ok(it) => emit(json!(["reply", n, it])),
                        Err(why) => emit(json!(["no", n, why.to_string()])),
                    }
                }));
            }
        }
    }
    Ok(())
}
