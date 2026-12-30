//! A tab of the person's own Chrome, lent to an agent. The person presses the button of a small extension on the tab;
//! Chrome then starts `program`, which only carries words between the extension and Nova's window (`Door`). What an
//! agent does in the tab is done by `nova_pages::chrome`.

mod known;

use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use nova_link::{Door as _, Local, Road, Stream};
use nova_pages::News;
pub use nova_pages::chrome::Tab;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

pub use known::{NAME, forget, introduce, is_known};

/// The extension's own id. It comes from the key in its manifest, so it is the same on every computer.
pub const ID: &str = "cckjfbnaoenmdjpbkajcfpkfemnlllhe";

/// Chrome reads at most 1 MB from us and sends up to 64.
const MOST: usize = 64 << 20;

/// Whether Chrome started this program, for our extension and no other.
pub fn is_call(first: &str) -> bool {
    first.trim_end_matches('/') == format!("chrome-extension://{ID}")
}

fn room(folder: &Path) -> PathBuf {
    folder.join("chrome")
}

/// Carries words both ways until one end is gone. `folder` is where Nova keeps its work.
pub fn program(folder: &Path) -> ExitCode {
    let carry = async {
        let nova = Local::of(&room(folder))?.dial().await?;
        let (mut from, mut to) = tokio::io::split(nova);
        let (mut said, mut says) = (tokio::io::stdin(), tokio::io::stdout());
        let out = async {
            // Tokio's own copy says nothing before its room is full or the other end waits.
            let mut some = vec![0; 1 << 16];
            loop {
                match from.read(&mut some).await? {
                    0 => return Ok(()),
                    n => says.write_all(&some[..n]).await?,
                }
                says.flush().await?;
            }
        };
        tokio::select! {
            done = tokio::io::copy(&mut said, &mut to) => done.map(|_| ()),
            done = out => done,
        }
    };
    let done: io::Result<()> = tokio::runtime::Builder::new_current_thread().enable_all().build().and_then(|runtime| {
        let done = runtime.block_on(carry);
        // A read of stdin cannot be given up, and nobody waits for it.
        runtime.shutdown_background();
        done
    });
    if done.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

pub enum What {
    /// The person lends this tab. What it is called and where it is comes as news.
    Lent(Tab),
    News(News),
}

/// Open as long as Nova's window is. Each tab that is lent has a number of its own.
pub struct Door {
    _threads: tokio::runtime::Runtime,
}

impl Door {
    pub fn open(folder: &Path, hear: impl Fn(u64, What) + Send + Sync + 'static) -> io::Result<Self> {
        let room = room(folder);
        std::fs::create_dir_all(&room)?;
        let threads = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build()?;
        let _in = threads.enter();
        let mut door = Local::of(&room)?.listen()?;
        let hear = Arc::new(hear);
        threads.spawn(async move {
            for number in 1.. {
                let Ok(stream) = door.next().await else { return };
                tokio::spawn(talk(stream, number, hear.clone()));
            }
        });
        Ok(Self { _threads: threads })
    }
}

async fn talk(stream: Box<dyn Stream>, number: u64, hear: Arc<impl Fn(u64, What) + Send + Sync + 'static>) {
    let (mut from, mut to) = tokio::io::split(stream);
    let (out, mut words) = mpsc::unbounded_channel::<Value>();
    let _ = out.send(json!({ "ready": true }));
    tokio::spawn(async move {
        while let Some(word) = words.recv().await {
            let word = word.to_string();
            let mut whole = (word.len() as u32).to_le_bytes().to_vec();
            whole.extend(word.as_bytes());
            if to.write_all(&whole).await.is_err() {
                return;
            }
        }
        let _ = to.shutdown().await;
    });
    let mut tab: Option<Tab> = None;
    while let Ok(word) = next(&mut from).await {
        if let Some(tab) = &tab {
            tab.heard(&word);
        } else if word["lent"] == true {
            let (out, hear) = (out.clone(), hear.clone());
            let told = hear.clone();
            let new = Tab::new(move |word| drop(out.send(word)), move |news| told(number, What::News(news)));
            hear(number, What::Lent(new.clone()));
            tab = Some(new);
        }
    }
    if let Some(tab) = tab {
        tab.heard(&json!({ "ended": "Chrome was closed." }));
    }
}

/// One word: its length, then JSON. The way Chrome itself writes them.
async fn next(from: &mut (impl AsyncRead + Unpin)) -> io::Result<Value> {
    let long = from.read_u32_le().await? as usize;
    if long > MOST {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut word = vec![0; long];
    from.read_exact(&mut word).await?;
    Ok(serde_json::from_slice(&word)?)
}
