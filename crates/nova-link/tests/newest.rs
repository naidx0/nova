//! What a computer hears of another one of its person that brings itself to the newest Nova, with made-up ones.
use nova_link::{Ear, Later, Line, Out, Road, Stands, Stream, follow, open};
use nova_model::{Host, HostId, HowFar, HowNew, Newest};
use std::{io, time::Duration};
use tokio::{sync::mpsc, time::timeout};

type Lines = mpsc::UnboundedSender<Box<dyn Stream>>;

/// Dials reach the test, as long as it wants to hear them.
struct To(Lines);

impl Road for To {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let (near, far) = tokio::io::duplex(1 << 16);
            self.0.send(Box::new(far)).map_err(|_| io::ErrorKind::NotConnected)?;
            Ok(Box::new(near) as Box<dyn Stream>)
        })
    }
}

async fn comes(all: &mut mpsc::UnboundedReceiver<Box<dyn Stream>>) -> (Ear, Line, Newest) {
    let stream = timeout(Duration::from_secs(60), all.recv()).await.expect("no dial").expect("a line");
    let (mut ear, line, send) = open(stream);
    tokio::spawn(send);
    let ask = ear.next().await.expect("the question");
    (ear, line, ask)
}

/// The other one ends the line.
fn gone(ear: Ear, line: &Line) {
    drop(ear);
    line.end(None);
}

fn says(line: &Line, far: HowNew) {
    let host = Host {
        id: HostId::new(),
        name: "Studio".into(),
        system: "test".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    line.send(Out::words(&HowFar { host, far }).expect("words"));
}

const PRESS: Newest = Newest { begins: true, now: false };

#[tokio::test(start_paused = true)]
async fn a_nova_from_before_this_is_told_apart_from_one_that_is_away() {
    let (to, mut lines) = mpsc::unbounded_channel();
    let mut it = follow(To(to), Newest::default());
    let (ear, line, ask) = comes(&mut lines).await;
    assert_eq!(ask, Newest::default(), "to look begins nothing");
    // An engine that ends right now is silent as well.
    gone(ear, &line);
    let (ear, line, _) = comes(&mut lines).await;
    assert_eq!(*it.stands.borrow(), Stands::Dials, "one silent end says nothing yet");
    // It reads the question, knows no such word and ends the line, each time.
    gone(ear, &line);
    assert_eq!(*it.stands.wait_for(|it| *it != Stands::Dials).await.expect("news"), Stands::Old);
    // Somebody updated it there.
    let (_ear, line, _) = comes(&mut lines).await;
    says(&line, HowNew::Newest);
    it.stands.wait_for(|it| matches!(it, Stands::Says(_))).await.expect("news");
    drop(lines);
    gone(_ear, &line);
    assert_eq!(*it.stands.wait_for(|it| !matches!(it, Stands::Says(_))).await.expect("news"), Stands::Away);
}

#[tokio::test(start_paused = true)]
async fn a_press_is_kept_until_it_is_back_and_said_no_more_once_it_is_done() {
    let (to, mut lines) = mpsc::unbounded_channel();
    let it = follow(To(to), Newest::default());
    let (ear, line, _) = comes(&mut lines).await;
    gone(ear, &line);
    it.brings(false);
    let (ear, line, ask) = comes(&mut lines).await;
    assert_eq!(ask, PRESS);
    says(&line, HowNew::Getting { version: "2".into(), percent: 4 });
    let mut stands = it.stands.clone();
    stands.wait_for(|it| matches!(it, Stands::Says(_))).await.expect("news");
    gone(ear, &line);
    let (mut ear, line, ask) = comes(&mut lines).await;
    assert_eq!(ask, PRESS, "the line broke in the middle");
    it.hurries();
    assert_eq!(ear.next::<Newest>().await.expect("said"), Newest { begins: false, now: true });
    says(&line, HowNew::NoRoom);
    stands.wait_for(|it| matches!(it, Stands::Says(it) if it.far == HowNew::NoRoom)).await.expect("news");
    gone(ear, &line);
    let (_ear, _line, ask) = comes(&mut lines).await;
    assert_eq!(ask, Newest::default(), "it is over, and nothing begins it again by itself");
}

#[tokio::test(start_paused = true)]
async fn one_that_goes_to_change_over_is_not_away_until_it_takes_too_long() {
    let (to, mut lines) = mpsc::unbounded_channel();
    let mut it = follow(To(to), Newest::default());
    it.brings(false);
    let (ear, line, _) = comes(&mut lines).await;
    let change = HowNew::Changes { version: "2".into() };
    says(&line, change.clone());
    it.stands.wait_for(|it| matches!(it, Stands::Says(it) if it.far == change)).await.expect("news");
    gone(ear, &line);
    drop(lines);
    tokio::time::sleep(Duration::from_secs(100)).await;
    assert!(matches!(&*it.stands.borrow(), Stands::Says(it) if it.far == change));
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(*it.stands.borrow(), Stands::NotBack);
}

/// 68: it is awake, and its line broke in the middle of the way.
#[tokio::test(start_paused = true)]
async fn one_whose_line_breaks_in_the_middle_is_not_away_at_once() {
    let (to, mut lines) = mpsc::unbounded_channel();
    let mut it = follow(To(to), Newest::default());
    it.brings(false);
    let (ear, line, _) = comes(&mut lines).await;
    let far = HowNew::Getting { version: "2".into(), percent: 4 };
    says(&line, far.clone());
    it.stands.wait_for(|it| matches!(it, Stands::Says(it) if it.far == far)).await.expect("news");
    gone(ear, &line);
    drop(lines);
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert!(matches!(&*it.stands.borrow(), Stands::Says(it) if it.far == far));
    tokio::time::sleep(Duration::from_secs(100)).await;
    assert_eq!(*it.stands.borrow(), Stands::Away);
}

/// "Finish now" is about the work that the person saw, and never about that of the engine after it.
#[tokio::test(start_paused = true)]
async fn finish_now_is_said_to_one_engine_and_not_to_the_next() {
    let (to, mut lines) = mpsc::unbounded_channel();
    let mut it = follow(To(to), Newest::default());
    it.brings(false);
    let (mut ear, line, ask) = comes(&mut lines).await;
    assert_eq!(ask, PRESS);
    says(&line, HowNew::Waits { version: "2".into(), sessions: vec!["One".into()], terminals: 0 });
    it.stands.wait_for(|it| matches!(it, Stands::Says(_))).await.expect("news");
    it.hurries();
    assert!(ear.next::<Newest>().await.expect("said").now);
    gone(ear, &line);
    let (_ear, _line, ask) = comes(&mut lines).await;
    assert_eq!(ask, PRESS);
}
