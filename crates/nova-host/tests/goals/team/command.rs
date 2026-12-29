//! A genuine editor pipe and a saved command use the same running test host.
use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn swarm_board_the_editor_and_a_saved_worker_keep_their_permissions_apart() {
    for (answer, buys, finding) in
        [(Answer::Deny, 0, "Found 1 tea, bought 0"), (Answer::Allow, 1, "Found 1 tea, bought 1")]
    {
        let mut s = Shed::open("hold").await;
        let it = s.it;
        let data = s.room.path().join("nova");
        let cwd = s.mine("");
        let shop = tempfile::tempdir().unwrap();
        let shopper = crate::asks::acp::team::shopper(&mut s.w, shop.path()).await;
        let calls = |tool: &str| {
            let log = fs::read_to_string(shop.path().join("log")).unwrap();
            let prefix = format!("call {tool} ");
            log.lines().filter(|line| line.starts_with(&prefix)).count()
        };
        let workspace = s.w.thing(it).workspace;
        let ordinary = ThingId::new();
        let kind = Kind::Thread { pick: Some(pick("fine")) };
        s.w.ok(Act::Make { id: ordinary, workspace, kind, name: None }).await;
        s.w.look_at(ordinary).await;
        s.w.say(ordinary, "say In the editor").await;
        s.w.ended(ordinary, 1).await;
        assert_eq!(s.w.words(ordinary), ["In the editor"]);

        s.w.ok(order(it, 1, 2, |g| g.picks = vec![shopper])).await;
        s.w.until("a team member", |w| w.thing(it).swarm.as_ref().is_some_and(|b| b.members.len() == 1)).await;
        let worker = s.w.thing(it).swarm.as_ref().unwrap().members[0];
        s.w.look_at(worker).await;
        s.w.until("a shop permission", |w| w.asks(worker).len() == 1).await;
        let ask = s.w.asks(worker)[0].id;
        assert_eq!(calls("buy"), 0);
        crate::editor::stdio::resume_beside_team(&mut s.w, &data, &cwd, ordinary, [it, worker]).await;
        assert!(s.w.busy(it) && s.w.busy(worker));
        assert_eq!(s.w.asks(worker)[0].state, AskState::Open);
        assert_eq!(calls("buy"), 0);

        s.w.ok(Act::Answer { ask, answer }).await;
        s.w.until("the worker reported its answer", |w| !w.busy(it)).await;
        assert!(s.w.ends(worker).len() >= 2, "expected a follow-up after the finding");
        assert_eq!(s.w.asks(worker).len(), 1);
        assert_eq!(s.w.words(worker), [finding]);
        assert_eq!((calls("find"), calls("buy")), (1, buys));
        let history = s.checks();
        let notes: Vec<_> = history
            .iter()
            .filter_map(|call| match call.board.as_deref() {
                Some(Entry::Finding { who, text }) if *who == worker => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(notes, [finding]);
        assert_eq!(s.w.no(Act::Answer { ask, answer: Answer::Allow }).await, NoCode::Late);
        assert_eq!(calls("buy"), buys);
    }
}
