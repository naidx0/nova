use super::{
    search::{call, find},
    *,
};

const ROWS: usize = 6_000;

/// What a service says goes into the agent's memory and stays there. Of a long answer it gets the beginning and the end, and
/// reads the rest where it needs it.
#[tokio::test]
async fn a_long_answer_is_cut_in_its_middle_and_read_on_only_in_its_own_session() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    added(&mut w, at, &shop.config("stand")).await;
    let (thread, other) = (w.thread().await, w.thread().await);
    let tool = &find(&mut w, thread, "stand find").await[0];
    let said = answer(&mut w, thread, &call(tool, &format!("long {ROWS}"))).await;
    assert!(said.len() < 42 << 10, "{} bytes", said.len());
    assert!(
        said.contains("row 1 of") && said.contains(&format!("row {ROWS} of")),
        "{} .. {}",
        &said[..99],
        &said[said.len() - 99..]
    );
    assert!(!said.contains("row 3000 of"));
    let way = said.lines().find(|it| it.contains("left out")).expect("it says that something is missing");
    let name = way.split('"').nth(1).expect("its name").to_owned();
    let from: usize =
        way.split("from ").nth(1).unwrap().split(|c: char| !c.is_numeric()).next().unwrap().parse().unwrap();
    assert!(said.contains(&format!("row {} of", from - 1)) && !said.contains(&format!("row {from} of")), "{way}");

    let read = |from: usize| format!("tool read {}", json!({"what": name, "from": from}));
    assert!(answer(&mut w, thread, &read(from)).await.contains(&format!("row {from} of")));
    assert!(answer(&mut w, thread, &read(3_000)).await.contains("row 3000 of"));
    let no = answer(&mut w, other, &read(3_000)).await;
    assert!(no.starts_with("No: ") && !no.contains("row 3000"), "{no}");
    // A name is no way out of its folder.
    let out = format!("tool read {}", json!({"what": format!("{name}/../../../nova.db")}));
    assert!(answer(&mut w, thread, &out).await.starts_with("No: "));

    let whole = || holds(at, "row 4500 of");
    assert_eq!(whole().len(), 1, "once, in Nova's own folder: {:?}", whole());
    w.ok(Act::Delete { id: thread }).await;
    let gone = async {
        while !whole().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), gone).await.expect("it goes with its session");
}

#[tokio::test]
async fn a_short_answer_comes_as_it_is_and_leaves_nothing_behind() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    added(&mut w, at, &shop.config("stand")).await;
    let thread = w.thread().await;
    let tool = &find(&mut w, thread, "stand find").await[0];
    let said = answer(&mut w, thread, &call(tool, "long 200")).await;
    assert!(said.contains("row 1 of") && said.contains("row 100 of") && said.contains("row 200 of"));
    assert!(!said.contains("left out") && !at.join("answers").exists());
}
