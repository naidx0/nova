use super::*;

#[tokio::test]
async fn swarm_board_an_open_mcp_question_survives_with_each_queued_correction_once() {
    let mut s = Shed::open(r#"tool ask {"question":"Which size?"}"#).await;
    let parent = s.it;
    s.w.ok(swarm_order(parent, 1, 3)).await;
    let worker = live_member(&mut s).await;
    s.w.look_at(worker).await;
    s.w.until("the worker is asking", |w| w.asks(worker).iter().any(|a| a.state == AskState::Open)).await;
    let ask = s.w.asks(worker)[0].id;
    let direct = s.w.say(worker, "say Check the cache").await;
    let withdrawn = s.w.say(worker, "say Ignore this").await;
    s.w.ok(Act::TakeBack { item: withdrawn }).await;
    s.w.say(parent, "say Keep the tests").await;
    let broadcast = |w: &Window| {
        w.all(worker)
            .find(|i| matches!(&i.body, Body::Said(m) if m.text == "say Keep the tests" && m.sent == Sent::Waiting))
            .map(|i| i.id)
    };
    s.w.until("both messages queued", |w| {
        w.sent(direct) == Some(Sent::Waiting) && w.sent(withdrawn) == Some(Sent::TakenBack) && broadcast(w).is_some()
    })
    .await;
    let broadcast = broadcast(&s.w).unwrap();

    s.kill().await;
    s.w.until("the interrupted turn", |w| w.ends(worker).contains(&Why::CutOff)).await;
    for item in [direct, broadcast] {
        assert_ne!(s.w.sent(item), Some(Sent::NotSent));
    }
    s.w.until("the corrections finished", |w| w.ends(worker).len() >= 3).await;
    assert_eq!(s.w.words(worker), ["Check the cache", "Keep the tests"]);
    assert_eq!(s.w.asks(worker)[0].state, AskState::Open);
    assert_eq!(s.w.asks(worker)[0].id, ask);
    let answer = Act::Answer { ask, answer: Answer::Words("Small".into()) };
    s.w.ok(answer.clone()).await;
    assert_eq!(s.w.no(answer).await, NoCode::Late);
    s.w.until("the team finished", |w| !w.busy(parent)).await;

    assert_eq!([direct, broadcast].map(|id| s.w.sent(id)), [Some(Sent::Taken); 2]);
    assert_eq!(s.w.sent(withdrawn), Some(Sent::TakenBack));
    assert_eq!(s.w.words(worker), ["Check the cache", "Keep the tests", "The answer: Small"]);
    assert!(s.recoveries().is_empty());
    let home = s.room.path().join("nova");
    assert_eq!(times_told(&home, "say Check the cache"), 1);
    assert_eq!(times_told(&home, "say Keep the tests"), 1);
    assert_eq!(times_told(&home, "say Ignore this"), 0);
}
