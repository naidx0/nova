//! Two remote windows on one real terminal. The program names each line it
//! received so that the terminal echo cannot stand in for a delivered order.
use crate::{
    Result, clock, issue,
    storefront::Shop,
    world::{Paired, World},
};
use tokio::time::{self, timeout};

mod desk {
    pub const LONG_ENOUGH: std::time::Duration = std::time::Duration::from_secs(5);
}
#[expect(clippy::unwrap_used, reason = "the host terminal test fixture asserts on a closed test channel")]
#[path = "../../nova-host/tests/desk/pane.rs"]
mod pane;
use pane::Pane;

async fn both(a: &mut Pane, b: &mut Pane, label: &'static str, done: impl Fn(&Pane) -> bool) -> Result<()> {
    timeout(desk::LONG_ENOUGH, async {
        while !done(a) || !done(b) {
            tokio::select! {
                next = a.down.recv() => a.take(next.ok_or_else(|| issue("ended", "the first pane closed"))?),
                next = b.down.recv() => b.take(next.ok_or_else(|| issue("ended", "the second pane closed"))?),
            }
        }
        Ok(())
    })
    .await
    .map_err(|_| issue("terminal", label))?
}

async fn order(world: &mut World, shop: &Shop, case: &str, tell: bool) -> Result<()> {
    let started = std::time::Instant::now();
    let mut a = Pane::by(world.road(1, 0)?, shop.terminal, pane::SIZE);
    let mut b = Pane::by(world.road(2, 0)?, shop.terminal, pane::SIZE);
    both(&mut a, &mut b, "no counter on both screens", |p| p.screen().contains("till ready")).await?;
    let run = a.copy.now.as_ref().expect("ready screen").run;
    let ready = started.elapsed();
    time::pause();
    world.net.cut();
    a.write(match case {
        "twice" => "order\rorder\rtotal\r",
        "skip" => "total\r",
        _ => "order\rtotal\r",
    });
    let cut = world.pass(6_000).await;
    let back = std::time::Instant::now();
    world.net.restore();
    time::resume();
    cut?;
    both(&mut a, &mut b, "the total did not arrive within five seconds", |p| p.screen().contains("received total"))
        .await?;
    let total = back.elapsed();
    b.write("close\r");
    both(&mut a, &mut b, "the terminal kept running", |p| p.copy.now.as_ref().is_some_and(|f| f.ended.is_some()))
        .await?;
    if tell {
        println!(
            "ready_ms={} total_after_restore_ms={} ended_after_restore_ms={} welcomes={},{}",
            ready.as_millis(),
            total.as_millis(),
            back.elapsed().as_millis(),
            a.welcomes,
            b.welcomes
        );
    }
    if a.screen() != b.screen() || [&a, &b].iter().any(|p| p.copy.now.as_ref().is_none_or(|f| f.run != run)) {
        return Err(issue("terminal", "two screens disagree on one run"));
    }
    let screen = a.screen();
    let count = screen.matches("received order").count();
    if count != 1 {
        return Err(issue("terminal", format!("the counter received {count} orders")));
    }
    if screen.matches("received total").count() != 1 || screen.matches("received close").count() != 1 {
        return Err(issue("terminal", "the total or close was lost or repeated"));
    }
    if tell {
        println!("1 order, 2 matching screens, 1 ended run");
    }
    Ok(())
}

pub fn run(paired: &Paired, seed: u64, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    if !actions.contains(&0) {
        return Ok(());
    }
    clock(async {
        let mut world = World::new(paired, seed).await?;
        let shop = Shop::new(&mut world, &[]).await?;
        // Only the child process needs wall time, not the devices' closing timers.
        time::resume();
        let result = order(&mut world, &shop, case, tell).await;
        time::pause();
        world.close().await;
        result
    })
}
