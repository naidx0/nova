//! What the engine holds in memory. What a day of work took goes back to the system when nobody works any more, once and not by a
//! clock: the allocator keeps what was let go of, and SQLite what it read, and a person sees both in the system's own list.

use crate::{Host, lock};
use std::{sync::Arc, time::Duration};
use tokio::{task::spawn_blocking, time::timeout};

/// So long nothing more came, as the next message often follows at once.
const CALM: Duration = Duration::from_secs(5);

pub(crate) async fn keep(host: Arc<Host>) {
    let over = host.core().works.over.clone();
    loop {
        over.notified().await;
        while timeout(CALM, over.notified()).await.is_ok() {}
        // Its end tells it once more.
        if !host.core().works.all.is_empty() {
            continue;
        }
        let here = host.clone();
        let gives = move || {
            here.core().store.rests();
            lock(&here.finder).rests();
            nova_first::gives_back();
        };
        // One that breaks is asked again the next time.
        _ = spawn_blocking(gives).await;
    }
}
