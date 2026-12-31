//! A browser save can fail after the individual database request has succeeded.
use nova_desk::{Out, Show};
use nova_model::{Down, Get, HostId, ThingId, Up};
use std::io;
use tokio::sync::mpsc::UnboundedSender;

pub async fn dispatch(
    outputs: Vec<Out>,
    host: Option<HostId>,
    up: &UnboundedSender<(Option<HostId>, Up)>,
    save: impl AsyncFn(String, Option<Vec<u8>>) -> io::Result<()>,
) -> io::Result<Option<String>> {
    let mut note = None;
    for output in outputs {
        match output {
            Out::Keep { name, bytes, .. } => save(name, bytes).await?,
            Out::Say { road, up: message } => {
                if road != "web" {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                up.send((host, message)).map_err(|_| io::ErrorKind::BrokenPipe)?;
            }
            Out::Show(Show::Note(text) | Show::Missed { words: text, .. }) => note = Some(text),
            Out::Show(_) => {}
        }
    }
    Ok(note)
}

// The desk counts questions from one. Zero is the page's check, ordered behind the host's changes.
#[derive(Default)]
pub struct Wake {
    sent: u32,
    pub heard: u32,
}

impl Wake {
    pub fn ask(&mut self, wanted: u32) -> Option<Up> {
        if self.heard != self.sent || self.heard == wanted {
            return None;
        }
        self.sent = wanted;
        Some(Up::Get {
            id: 0,
            get: Get::Older { thing: ThingId(Default::default()), before: 0, count: 0, light: false },
        })
    }

    pub fn heard(&mut self, down: &Down) -> bool {
        if self.sent == self.heard || !matches!(down, Down::Got { id: 0, .. }) {
            return false;
        }
        self.heard = self.sent;
        true
    }
}
