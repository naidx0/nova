use crate::{
    Road,
    tasks::time::{sleep, timeout},
};
use std::{future::Future, time::Duration};

/// Why there was no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missed {
    /// The computer there is away, and that is certain.
    Away,
    /// It could not be reached in time, and nobody knows whether it is away.
    Unknown,
}

/// Asks a computer again and again: until it answers, or it is certain that it is away, or `most` is over. One that was away
/// can be back since, so it is asked for `least` in any case.
pub async fn until_known<T, F: Future<Output = Option<T>>>(
    road: &(impl Road + ?Sized),
    least: Duration,
    most: Duration,
    mut once: impl FnMut() -> F,
) -> Result<T, Missed> {
    let asks = async {
        loop {
            if let Some(it) = once().await {
                return it;
            }
            sleep(Duration::from_millis(100)).await;
        }
    };
    let known = async {
        tokio::select! {
            biased;
            it = asks => Ok(it),
            _ = async { tokio::join!(road.gone(), sleep(least)) } => Err(Missed::Away),
        }
    };
    timeout(most, known).await.unwrap_or(Err(Missed::Unknown))
}
