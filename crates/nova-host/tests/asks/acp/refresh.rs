use super::*;
use nova_model::health::Is;

async fn changed(before: &str, after: &str) -> (AgentInfo, Is) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = run(dir.path(), &[]);
    fake::install(&data, "Pear", PROTOCOL, before);
    let mut w = Window::open(&data);
    let command = AcpCommand { command: "Pear-acp".into(), label: "Pear".into() };
    let Got::AcpChanged(name) = request(&mut w, Get::Acp(AskAcp::Add(command))).await.unwrap() else { panic!() };
    let old = ready(&mut w, "Pear").await.remove(0);
    assert_eq!(old.name, name);
    assert!(old.usable());
    assert_eq!(old.can.holds_asks, before != "plain");
    drop((w, first));

    fake::install(&data, "Pear", PROTOCOL, after);
    let _host = run(dir.path(), &[]);
    let mut w = Window::open(&data);
    let all = list(&mut w).await;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].name, name);
    let checked = super::super::checked(&mut w, &name).await.0;
    let now = all.into_iter().next().unwrap();
    drop((w, _host));
    let _host = run(dir.path(), &[]);
    let mut w = Window::open(&data);
    let again = list(&mut w).await.remove(0);
    assert_eq!((again.usable(), again.can.holds_asks), (now.usable(), now.can.holds_asks));
    (now, checked)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_saved_agent_that_no_longer_opens_a_session_cannot_appear_ready() {
    let (now, checked) = changed("versionless", "no-session").await;
    assert!(!now.usable() && now.models.is_empty(), "{now:?}");
    assert_ne!(checked, Is::Good);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_program_offers_its_current_permission_modes() {
    for (from, to, asks) in [("versionless", "plain", false), ("plain", "versionless", true)] {
        let (now, checked) = changed(from, to).await;
        assert!(now.usable(), "{to}");
        assert_eq!(now.can.holds_asks, asks, "{to}");
        assert_eq!(checked, Is::Good);
    }
}
