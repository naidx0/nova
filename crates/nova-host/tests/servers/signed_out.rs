//! One word signs out of a service on this computer, wherever the person said it. The engine does that by itself, so it also
//! happens when nobody sits there and no window is open.
use super::{sign_in::Orchard, *};
use nova_model::servers::{Login, NO_KEY};

fn now() -> Ms {
    nova_store::now()
}

/// The person says it, or another computer gives it on.
async fn says(w: &mut Window, of: OutOf, on: HostId, at: Ms) {
    w.ok(Act::SignOuts(vec![SignOut { of, on, at, stays: false, done: false }])).await;
}

async fn done(w: &mut Window, of: OutOf) {
    w.until("it is done", |w| w.signed.outs.iter().any(|it| it.of == of && it.done)).await;
}

fn login(w: &Window, id: ServerId) -> Option<Login> {
    w.servers[&id].login
}

#[tokio::test]
async fn a_word_from_another_computer_signs_out_of_a_service_once() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = Engine::start(at);
    let mut w = Window::open(at);
    let before = now();
    // This one lets in who signs in a second time. The other takes its code once and stops the test at a second one.
    let said = json!({"id": "c1", "body": "Hello", "createdAt": super::came::ago(3), "author": {"name": "Ada"}});
    let site = Orchard::linear(said).await;
    let id = site.signed_in(&mut w, at).await;
    let here = w.on.unwrap();
    // It is for another computer, or was said before the person signed in here.
    says(&mut w, OutOf::Service(id), HostId::new(), now()).await;
    says(&mut w, OutOf::Service(id), here, before).await;
    done(&mut w, OutOf::Service(id)).await;
    assert_eq!(login(&w, id), Some(Login::Saved));
    let said = now();
    says(&mut w, OutOf::Service(id), here, said).await;
    w.until("one is signed out", |w| login(w, id) == Some(Login::Needed)).await;
    done(&mut w, OutOf::Service(id)).await;
    // Signed in once more, one stays that, though the others say it again and again until they hear that it is done.
    let back = site.visit(at, id).await;
    site.allow(back).await;
    works(&mut w, id).await;
    says(&mut w, OutOf::Service(id), here, said).await;
    says(&mut w, OutOf::All, here, said).await;
    assert_eq!(login(&w, id), Some(Login::Saved));
    let thread = w.thread().await;
    let issues = answer(&mut w, thread, "use linear list_issues {}").await;
    assert!(issues.contains("Never charge twice 12"), "{issues}");
}

/// Here the browser asks for a wider right, and what one had goes on until it has answered. Who signs out has neither.
#[tokio::test]
async fn who_signs_out_while_the_browser_asks_for_more_is_out() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = Engine::start(at);
    let mut w = Window::open(at);
    let site = Orchard::open().await;
    let id = site.signed_in(&mut w, at).await;
    w.ok(Act::Server(DoServer::May { id, may: May::Agents })).await;
    _ = site.visit_for(at, id, "fruit.read fruit.write").await;
    w.until("the browser asks", |w| login(w, id) == Some(Login::Waiting)).await;
    let here = w.on.unwrap();
    says(&mut w, OutOf::Service(id), here, now()).await;
    w.until("one is signed out", |w| login(w, id) == Some(Login::Needed)).await;
    assert!(!w.servers[&id].apart);
}

/// A key that one pasted is a sign-in, too. An agent that works with it does not go on with what it has open.
#[tokio::test]
async fn a_key_that_one_gave_a_service_leaves_this_computer() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _engine = Engine::start(at);
    let mut w = Window::open(at);
    let id = added(&mut w, at, &shop.config("shop")).await;
    let here = w.on.unwrap();
    let thread = w.thread().await;
    assert_eq!(answer(&mut w, thread, "use shop key {}").await, "The key is right");
    assert_eq!(shop.running(), 1);
    let said = now();
    says(&mut w, OutOf::Service(id), here, said).await;
    fails(&mut w, id, NO_KEY).await;
    done(&mut w, OutOf::Service(id)).await;
    shop.none_runs(Duration::from_secs(5)).await;
    let no = answer(&mut w, thread, "use shop key {}").await;
    assert!(no.contains(NO_KEY) || no.starts_with("No: "), "{no}");
    // It lies in the store no more: who tries it hears the same.
    let was = w.servers[&id].rev;
    w.ok(Act::Server(DoServer::Try { id })).await;
    w.until("it was tried", |w| w.servers[&id].rev > was && w.servers[&id].works != Works::Trying).await;
    fails(&mut w, id, NO_KEY).await;
    // With its key again it is as it was, and the same word takes nothing away any more.
    assert_eq!(add(at, &shop.config("shop")).await.unwrap(), [id]);
    works(&mut w, id).await;
    says(&mut w, OutOf::Service(id), here, said).await;
    says(&mut w, OutOf::All, here, said).await;
    assert_eq!(w.servers[&id].works, Works::Yes);
    assert_eq!(answer(&mut w, thread, "use shop key {}").await, "The key is right");
}

/// "Sign out of everything": each service, each key and the password of each mailbox. The websites are in the browser, so what
/// was said waits until a window here has done its part.
#[tokio::test]
async fn out_of_everything_is_out_of_each_service_key_and_mailbox() {
    let (folder, shop, plain) = (tempfile::tempdir().unwrap(), Shop::new(), Shop::new());
    let at = folder.path();
    let post = PostOffice::open("abcd", &[]).unwrap();
    let mut engine = Engine::start(at);
    let mut w = Window::open(at);
    let Reach::Program { command, args } = Reach::to_mailbox("me@example.com", &post.imap, &post.smtp) else { return };
    let text = json!({"command": command, "args": args, "env": {"PASSWORD": "abcd"}}).to_string();
    let mailbox = added(&mut w, at, &text).await;
    let here = w.on.unwrap();
    let keyed = added(&mut w, at, &shop.config("stall")).await;
    let free = added(&mut w, at, &plain.plain()).await;
    let site = Orchard::open().await;
    let orchard = site.signed_in(&mut w, at).await;
    let said = now();
    says(&mut w, OutOf::All, here, said).await;
    w.until("one is signed out", |w| login(w, orchard) == Some(Login::Needed)).await;
    fails(&mut w, keyed, NO_KEY).await;
    fails(&mut w, mailbox, "no password for it any more").await;
    assert_eq!(w.servers[&free].works, Works::Yes, "nobody signed in to that one");
    let all = |w: &Window| w.signed.outs.iter().find(|it| it.of == OutOf::All).cloned();
    w.until("it is known", |w| all(w).is_some()).await;
    assert!(all(&w).unwrap().waits(), "{:?}", w.signed);
    // Also an engine that begins anew keeps it, and it does nothing twice.
    engine.kill_and_start();
    let mut w = Window::open(at);
    w.until("it waits on", |w| all(w).is_some_and(|it| it.waits()) && w.servers.len() == 4).await;
    assert_eq!(add(at, &shop.config("stall")).await.unwrap(), [keyed]);
    works(&mut w, keyed).await;
    w.ok(Act::SignOuts(vec![SignOut { of: OutOf::All, on: here, at: said, stays: false, done: true }])).await;
    done(&mut w, OutOf::All).await;
    assert_eq!(w.servers[&keyed].works, Works::Yes);
    for secret in site.secrets().map(String::as_str).chain([SECRET]) {
        assert!(holds(at, secret).is_empty(), "a sign-in was written down");
    }
}
