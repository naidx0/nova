//! What goes over the line between two computers of the person: names and results, and never what signs in to something.
use super::*;
use crate::house::{House, LONG_ENOUGH, Seat};
use nova_link::Out;
use nova_model::{
    health::{Health, Part},
    servers::{Across, FromService, Plugin, ServiceCall},
};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

/// What a person has at that computer, each a word that stands nowhere else.
const KEY: &str = "KEY-of-the-shop-s3cret-0123456789";
const PASSWORD: &str = "PASSWORD-of-the-mailbox-7741";
const HOOK: &str = "fetch-the-water-from-the-well";

/// All that went over a line, in both directions.
type Heard = Arc<Mutex<Vec<u8>>>;

/// Somebody who reads along on a line.
fn tapped(line: DuplexStream, heard: &Heard) -> DuplexStream {
    let (near, far) = tokio::io::duplex(1 << 20);
    let ((mut a, mut b), (mut c, mut d)) = (tokio::io::split(line), tokio::io::split(far));
    async fn copy(from: &mut (impl AsyncReadExt + Unpin), to: &mut (impl AsyncWriteExt + Unpin), heard: Heard) {
        let mut bytes = vec![0; 1 << 16];
        while let Ok(n @ 1..) = from.read(&mut bytes).await {
            heard.lock().unwrap().extend_from_slice(&bytes[..n]);
            if to.write_all(&bytes[..n]).await.is_err() {
                return;
            }
        }
        _ = to.shutdown().await;
    }
    let (up, down) = (heard.clone(), heard.clone());
    tokio::spawn(async move { copy(&mut c, &mut b, up).await });
    tokio::spawn(async move { copy(&mut a, &mut d, down).await });
    near
}

async fn gets(seat: &mut Seat, get: Get) -> Result<Got, No> {
    let id = uuid::Uuid::now_v7().as_u64_pair().1 >> 12;
    seat.up(&Up::Get { id, get });
    loop {
        if let Down::Got { id: came, got } = seat.hear().await.unwrap()
            && came == id
        {
            return got;
        }
    }
}

/// A plugin with a service, and with a command at the start that has a key in it.
async fn plugs_in(home: &Path, bundle: &Path) -> Plugin {
    fs::create_dir(bundle.join(".claude-plugin")).unwrap();
    fs::write(bundle.join(".claude-plugin/plugin.json"), r#"{"name":"tea"}"#).unwrap();
    fs::write(bundle.join(".mcp.json"), r#"{"mcpServers":{"pot":{"command":"echo","args":["hello"]}}}"#).unwrap();
    fs::create_dir(bundle.join("hooks")).unwrap();
    let hook = json!({"type": "command", "command": format!("echo {HOOK}")});
    let hooks = json!({"hooks": {"SessionStart": [{"hooks": [hook]}]}});
    fs::write(bundle.join("hooks/hooks.json"), hooks.to_string()).unwrap();
    let folder = bundle.display().to_string();
    let id = plugin(home, AskServer::Preview { folder: folder.clone() }).await.unwrap().remove(0).id;
    plugin(home, AskServer::Install { folder, id, selected: vec![0, 1] }).await.unwrap().remove(0)
}

#[tokio::test]
async fn another_computer_of_the_person_hears_which_plugins_are_here_and_nothing_of_what_they_run() {
    let (house, mut owner) = House::new().await;
    let bundle = tempfile::tempdir().unwrap();
    let own = plugs_in(house.folder.path(), bundle.path()).await;
    assert!(own.parts.iter().any(|it| it.contains(HOOK)), "the person sees it on this computer: {own:?}");
    let mut far = Seat::at(Box::new(reads::from_there(&house).await));
    let got = gets(&mut far, Get::Server(AskServer::Plugins)).await;
    let told = Plugin { parts: vec![], defaults: 0, issue: None, ..own.clone() };
    assert_eq!(got, Ok(Got::Plugins(vec![told])));
    // To take one away or to bring one is for the computer itself, as before.
    for ask in [
        AskServer::RemovePlugin { id: own.id },
        AskServer::Preview { folder: bundle.path().display().to_string() },
        AskServer::SignIn { server: own.servers[0] },
    ] {
        assert_eq!(gets(&mut far, Get::Server(ask)).await.unwrap_err().code, NoCode::Forbidden);
    }
    let (_, mut guest) = house.guest(&mut owner, rooms::May::Ask, rooms::See::All, "Ada").await;
    assert_eq!(gets(&mut guest, Get::Server(AskServer::Plugins)).await.unwrap_err().code, NoCode::Forbidden);
    assert!(!guest.all().contains("tea") && !guest.all().contains(&own.id.to_string()));
}

/// Somebody works a whole day at one computer with what is signed in at another, and all of that line is read along.
#[tokio::test]
async fn no_password_key_or_sign_in_goes_over_the_line_between_computers() {
    let (house, mut owner) = House::new().await;
    let home = house.folder.path();
    let (shop, bundle) = (Shop::new(), tempfile::tempdir().unwrap());
    let mut w = Window::open(home);

    // What that computer has for itself: a sign-in in the browser, a key, the password of a mailbox, a command of a plugin.
    let site = sign_in::Orchard::open().await;
    let orchard = site.signed_in(&mut w, home).await;
    let key = json!({"mcpServers": {"shop": {"command": NOVA,
        "args": ["pretend-server", shop.at.path()], "env": {"TOKEN": KEY}}}});
    let stall = added(&mut w, home, &key.to_string()).await;
    let post = PostOffice::open(PASSWORD, &["From: Printer <p@example.com>\nSubject: Paper\n\n300 g?\n"]).unwrap();
    let Reach::Program { command, args } = Reach::to_mailbox("shop@example.com", &post.imap, &post.smtp) else {
        unreachable!()
    };
    let text = json!({"command": command, "args": args, "env": {"PASSWORD": PASSWORD}}).to_string();
    let mailbox = added(&mut w, home, &text).await;
    plugs_in(home, bundle.path()).await;

    let heard = Heard::default();
    let mut far = Seat::at(Box::new(tapped(reads::from_there(&house).await, &heard)));
    far.open(house.thread);
    let all = [orchard, stall, mailbox];
    let lists = [
        Get::Agents,
        Get::Server(AskServer::Plugins),
        Get::Server(AskServer::SignIn { server: orchard }),
        Get::Skills(house.space),
        Get::Plans,
        Get::Library,
        Get::Takes { disk: true },
        Get::Folders(home.display().to_string()),
        Get::Find { text: "tea".into(), count: 50 },
        Get::Names { workspace: house.space, thing: house.thread },
    ];
    let checks = [Part::Here, Part::Relay, Part::Github, Part::Agent("pretend".into())];
    let checks = checks.into_iter().chain(all.map(Part::Server)).map(Get::Check);
    for get in lists.into_iter().chain(checks) {
        _ = gets(&mut far, get).await;
    }
    // An agent works there for the person who sits here, with all three.
    far.does(Act::Server(DoServer::Agents { id: mailbox, on: true })).await;
    far.does(Act::Server(DoServer::May { id: stall, may: May::Agents })).await;
    for (say, words) in [
        ("use shop key {}", "The key is right"),
        ("use shop buy {\"what\": \"tea\"}", "buy: tea"),
        ("use mail list_unread_mail {}", "300 g?"),
        ("servers", "Servers: "),
    ] {
        far.says(house.thread, say).await;
        far.until(words, |s| s.talk().iter().any(|(by, it)| by.is_none() && it.contains(words))).await;
        far.until_over().await;
    }
    // An agent on this computer uses a service there.
    let speaks = async |what: &Across| {
        let (mut ear, line, send) = nova_link::open(Box::new(tapped(reads::from_there(&house).await, &heard)));
        tokio::spawn(send);
        line.send(Out::words(what).unwrap());
        reads::hears(&mut ear).await
    };
    let list = speaks(&Across::ServiceList { workspace: house.space, reads: false }).await;
    let Some(Ok(FromService::List { services, .. })) = list else { panic!("no list") };
    assert!(services.len() >= 3);
    let it = services.iter().find(|it| it.id == stall).unwrap();
    let tool = it.tools.iter().find(|it| it["name"] == "key").unwrap();
    let choice = uuid::Uuid::new_v5(&stall.0, tool.to_string().as_bytes()).simple().to_string()[..16].to_owned();
    let call = ServiceCall {
        id: uuid::Uuid::now_v7(),
        workspace: house.space,
        reads: false,
        server: it.name.clone(),
        choice,
        arguments: json!({}),
    };
    assert!(matches!(speaks(&Across::ServiceCall(call)).await, Some(Ok(FromService::Answer(_)))));
    // Things go wrong there, are tried again, switched off and signed out.
    shop.behave("leak");
    for act in [
        DoServer::Try { id: stall },
        DoServer::Try { id: mailbox },
        DoServer::Switch { id: stall, on: false },
        DoServer::Switch { id: stall, on: true },
        DoServer::SignOut { id: orchard },
    ] {
        far.does(Act::Server(act)).await;
    }
    for part in all.map(Part::Server) {
        let came = gets(&mut far, Get::Check(part)).await;
        assert!(matches!(came, Ok(Got::Checked(Health { .. }))), "{came:?}");
    }
    let signed_out =
        |row: &Row| matches!(row, Row::Server(it) if it.id == orchard && it.login == Some(servers::Login::Needed));
    let has = |s: &Seat| s.heard.iter().any(|it| matches!(it, Down::Rows { rows, .. } if rows.iter().any(signed_out)));
    far.until("it is signed out", has).await;

    // A copy: whoever reads along wants the lock with the next word, and the last line here waits for one.
    let heard = heard.lock().unwrap().clone();
    let holds = |words: &str| heard.windows(words.len()).any(|it| it == words.as_bytes());
    assert!(holds("Secret project") && holds("The key is right"), "this reads what goes over the line");
    let secrets = [KEY, PASSWORD, HOOK].into_iter().chain(site.secrets().map(String::as_str));
    for secret in secrets {
        assert!(!holds(secret), "{secret} went over the line");
        // Of a plugin its own folder has the command, since it is started from there.
        assert!(secret == HOOK || super::holds(home, secret).is_empty(), "{secret} is in a file or a log");
        assert!(!owner.all().contains(secret), "{secret} was told to a window");
    }
    _ = tokio::time::timeout(LONG_ENOUGH, owner.act(Act::Stop { thing: house.thread })).await;
}
