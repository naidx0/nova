//! What goes over the line between two computers of the person: names and results, and never what signs in to something. The
//! one exception is a saved password of a site, sealed for the window that asked, after the person gave it away themselves.
use super::*;
use crate::house::{House, LONG_ENOUGH, Seat};
use nova_link::Out;
use nova_model::{
    carry::{AskCarry, Carried, Carries, Carry, FromCarry, GotCarry, Ticked},
    health::{Health, Part},
    passwords::{AskPasswords, Gives, GotPasswords, Passwords, PasswordsAsk, Sealed, Wish},
    servers::{Across, FromService, Plugin, ServiceCall},
};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

/// What a person has at that computer, each a word that stands nowhere else.
const KEY: &str = "KEY-of-the-shop-s3cret-0123456789";
const PASSWORD: &str = "PASSWORD-of-the-mailbox-7741";
const HOOK: &str = "fetch-the-water-from-the-well";
/// Kept in the window's own browser, with the site that it is for.
const SAVED: [&str; 2] = ["saved.example", "SAVED-at-a-site-5520"];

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

/// The other computer brings over all that is here: it asks what there is, and then for the files of everything it was told,
/// and also of what stays. A key lies in every place that one of them has.
async fn comes_over(house: &House, far: &mut Seat, w: &mut Window, tea: &Path) {
    let home = house.folder.path();
    let skill = |name: &str, about: &str, file: &str, text: &str| {
        let folder = home.join(".agents/skills").join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("SKILL.md"), format!("---\nname: {name}\ndescription: {about}\n---\nWords.\n")).unwrap();
        fs::write(folder.join(file), text).unwrap();
    };
    skill("plain", "Nothing in it", "notes.md", "Pour slowly.");
    skill("told", &format!("Its key is {KEY}"), "notes.md", "Pour slowly.");
    skill("typed", "A key in a file", ".env", &format!("TOKEN={KEY}"));
    skill("drawn", "A key behind a picture", "a.png", &format!("\u{89}PNG {KEY}"));
    skill("sealed", "A pretend key of another kind", "id_rsa", "-----BEGIN OPENSSH PRIVATE KEY-----\nexample\n");
    // One wrote it into its own folder after it was looked at.
    let bundle = fs::read_dir(home.join("plugins")).unwrap().flatten().next().unwrap().path();
    fs::write(bundle.join("state.json"), json!({"token": KEY}).to_string()).unwrap();
    for text in [
        format!("https://till.example/mcp?api_key={KEY}"),
        format!("https://ada:{PASSWORD}@books.example/mcp"),
        json!({"mcpServers": {"desk": {"url": "https://desk.example/mcp", "headers": {"X-Token": KEY}}}}).to_string(),
        json!({"mcpServers": {"kiln": {"command": NOVA, "args": ["pretend-server", "--token", KEY]}}}).to_string(),
    ] {
        add(home, &text).await.unwrap();
    }
    let set = |kind, key: &str, value: Option<String>, about: String| Carried {
        kind,
        key: key.into(),
        name: key.into(),
        about,
        from: String::new(),
        does: vec![],
        wants: vec![],
        signs_in: false,
        files: 0,
        off: false,
        starts: vec![],
        value,
        at: None,
        stamp: uuid::Uuid::new_v4(),
        stays: None,
    };
    let has = vec![
        set(Carries::Setting, "search", Some(format!("https://find.example/?token={KEY}&q=%s")), String::new()),
        set(Carries::Extension, "Night", None, format!("Knows {KEY}")),
        set(Carries::Setting, "frame", Some("black".into()), String::new()),
    ];
    w.send(Up::Get { id: 77, get: Get::Carry(AskCarry::Has(has)) });
    w.until("it took that", |w| w.got.iter().any(|it| *it == Got::Carry(GotCarry::Has))).await;

    let heard = Heard::default();
    let line = async |what: Carry| {
        let (mut ear, line, send) = nova_link::open(Box::new(tapped(reads::from_there(house).await, &heard)));
        tokio::spawn(send);
        line.send(Out::words(&what).unwrap());
        tokio::time::timeout(LONG_ENOUGH, ear.next::<Result<FromCarry, No>>()).await.unwrap().ok()
    };
    let Some(Ok(FromCarry::List { all, .. })) = line(Carry::CarryList).await else { panic!("no list") };
    let comes: Vec<_> = all.iter().filter(|it| it.stays.is_none()).map(|it| &*it.key).collect();
    for key in ["tea", "plain", "shop", "desk", "kiln", "frame"] {
        assert!(comes.contains(&key), "{key} can come: {all:#?}");
    }
    for key in ["told", "typed", "drawn", "sealed", "search", "Night"] {
        let it = all.iter().find(|it| it.key == key).unwrap();
        assert!(it.stays.is_some(), "{key} stays: {it:?}");
    }
    let mut files = 0;
    for it in &all {
        let what = Ticked { kind: it.kind, key: it.key.clone(), stamp: it.stamp, over: None };
        if let Some(Ok(FromCarry::Files(all))) = line(Carry::CarryFiles(what)).await {
            files += all.len();
            assert!(all.iter().all(|it| it.path != "state.json"), "what came later was not a part of it");
        }
    }
    assert_eq!(files, 2 + files_of(tea), "the files of the skill and of the plugin, and no others");
    // What a window asks for in place of an engine it does not get.
    for ask in [AskCarry::From { road: "x".into() }, AskCarry::Bring { road: "x".into(), all: vec![] }] {
        assert_eq!(gets(far, Get::Carry(ask)).await.unwrap_err().code, NoCode::Forbidden);
    }
    let heard = heard.lock().unwrap().clone();
    let holds = |words: &str| heard.windows(words.len()).any(|it| it == words.as_bytes());
    let coded = |words: &str| {
        use base64::Engine;
        let bytes: Vec<u8> = heard.clone();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let parts = text.split('"').filter_map(|it| base64::engine::general_purpose::STANDARD.decode(it).ok());
        parts.into_iter().any(|it| String::from_utf8_lossy(&it).contains(words))
    };
    // Everything else on this line keeps the command to itself, as the other two tests here ask. Only this question has it as an
    // answer: before the yes the person has to see what a plugin starts, and the yes is given at the computer that asks.
    assert!(holds(HOOK) && coded("Pour slowly."), "one sees what it starts, and this reads the files too");
    for secret in [KEY, PASSWORD, "b3BlbnNzaC1"] {
        assert!(!holds(secret) && !coded(secret), "{secret} went over the line");
    }
}

fn files_of(at: &Path) -> usize {
    let one = |it: fs::DirEntry| if it.path().is_dir() { files_of(&it.path()) } else { 1 };
    fs::read_dir(at).unwrap().flatten().map(one).sum()
}

/// The person gives a saved password to their other computer. Gives the piece that went.
async fn gives_a_password(house: &House, owner: &mut Seat, heard: &Heard) -> String {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let (key, id) = (nova_keys::Key::of(uuid::Uuid::new_v4().as_bytes()), uuid::Uuid::now_v7());
    let wish = Wish { id, lock: STANDARD.encode(key.lock().bytes()), only: vec![] };
    let (mut ear, line, send) = nova_link::open(Box::new(tapped(reads::from_there(house).await, heard)));
    tokio::spawn(send);
    line.send(Out::words(&Passwords::PasswordsWish { wish, name: "Laptop".into() }).unwrap());
    let asked = |s: &Seat| -> Option<PasswordsAsk> {
        s.heard.iter().find_map(|it| if let Down::Passwords(it) = it { Some(it.clone()) } else { None })
    };
    owner.until("the question", |s| asked(s).is_some()).await;
    let early = tokio::time::timeout(Duration::from_millis(300), ear.next::<serde_json::Value>()).await;
    assert!(early.is_err(), "nothing goes before the yes: {early:?}");
    let words = json!([[format!("https://{}", SAVED[0]), "ada", SAVED[1]]]).to_string();
    let sealed = STANDARD.encode(key.lock().seal(words.as_bytes(), &id.to_string()).unwrap());
    let gives = Some(Gives::Sealed(Sealed(sealed.clone())));
    let says = AskPasswords::Says { id: asked(owner).unwrap().id, gives };
    assert_eq!(gets(owner, Get::Passwords(says)).await, Ok(Got::Passwords(GotPasswords::Heard)));
    let came: Result<Gives, No> = tokio::time::timeout(LONG_ENOUGH, ear.next()).await.unwrap().unwrap();
    assert_eq!(came, Ok(Gives::Sealed(Sealed(sealed.clone()))));
    sealed
}

/// Somebody works a whole day at one computer with what is signed in at another, and all of that line is read along.
#[tokio::test]
async fn nothing_that_signs_in_goes_over_the_line_and_a_saved_password_only_sealed_after_the_yes() {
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
        Get::Carry(AskCarry::From { road: "the other computer".into() }),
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

    let sealed = gives_a_password(&house, &mut owner, &heard).await;

    // A copy: whoever reads along wants the lock with the next word, and the last line here waits for one.
    let heard = heard.lock().unwrap().clone();
    let holds = |words: &str| heard.windows(words.len()).any(|it| it == words.as_bytes());
    assert!(holds("Secret project") && holds("The key is right"), "this reads what goes over the line");
    assert!(holds(&sealed), "the one piece went");
    let secrets = [KEY, PASSWORD, HOOK].into_iter().chain(SAVED).chain(site.secrets().map(String::as_str));
    for secret in secrets {
        assert!(!holds(secret), "{secret} went over the line");
        // Of a plugin its own folder has the command, since it is started from there.
        assert!(secret == HOOK || super::holds(home, secret).is_empty(), "{secret} is in a file or a log");
        assert!(!owner.all().contains(secret), "{secret} was told to a window");
    }
    drop(heard);
    comes_over(&house, &mut far, &mut w, bundle.path()).await;
    _ = tokio::time::timeout(LONG_ENOUGH, owner.act(Act::Stop { thing: house.thread })).await;
}
