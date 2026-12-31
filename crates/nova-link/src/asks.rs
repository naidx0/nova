use crate::{
    Road,
    tasks::time::{sleep, timeout},
};
use std::{
    future::{Future, ready},
    time::Duration,
};
use tokio::sync::Notify;

/// Why there was no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missed {
    /// The computer there is away, and that is certain.
    Away,
    /// It could not be reached in time, and nobody knows whether it is away.
    Unknown,
}

/// One try. It can hang on a line that is dead already, and the next one takes another.
const TRY: Duration = Duration::from_secs(10);

/// Whether it is certain now that the computer there is away.
pub async fn is_gone(road: &(impl Road + ?Sized)) -> bool {
    tokio::select! {
        biased;
        () = road.gone() => true,
        () = ready(()) => false,
    }
}

/// Asks a computer again and again: until it answers, or it is certain that it is away, or `most` is over. One that was away
/// can be back since, so it is asked three times in any case, or for as long as `least` where it says nothing at all.
pub async fn until_known<T, F: Future<Output = Option<T>>>(
    road: &(impl Road + ?Sized),
    least: Duration,
    most: Duration,
    mut once: impl FnMut() -> F,
) -> Result<T, Missed> {
    let thrice = Notify::new();
    let asks = async {
        for tries in 1u32.. {
            if let Ok(Some(it)) = timeout(TRY, once()).await {
                return it;
            }
            if tries == 3 {
                thrice.notify_one();
            }
            sleep(Duration::from_millis(100)).await;
        }
        std::future::pending().await
    };
    let enough = async {
        tokio::select! {
            () = sleep(least) => {}
            () = thrice.notified() => {}
        }
    };
    let away = async {
        tokio::join!(road.gone(), enough);
        // That can be from before it was asked, and it may have called since.
        road.gone().await;
    };
    let known = async {
        tokio::select! {
            biased;
            it = asks => Ok(it),
            () = away => Err(Missed::Away),
        }
    };
    match timeout(most, known).await {
        Ok(it) => it,
        // Both times can be over at once, and then it was asked for long enough.
        Err(_) if is_gone(road).await => Err(Missed::Away),
        Err(_) => Err(Missed::Unknown),
    }
}
