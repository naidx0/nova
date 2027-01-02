//! A small site on this computer. The same port is two sites: 127.0.0.1 and localhost share no cookie, and a frame of
//! one in the other is drawn by a program of its own.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[path = "heavy.rs"]
mod heavy;
#[path = "tries.rs"]
mod tries;

const DROP: &str = "(wait)";
/// Enough that it can be known again.
pub const FERRY: &str = "The ferry over the harbour leaves every 20 minutes from the old pier. On Sundays it does not run after \
    eight in the evening. A ticket for one person costs 4 euros and is sold on board.";

/// What a site asks before it offers a passkey, and it tells what it heard.
const ASKS_KEYS: &str = "<script>(async()=>{const P=PublicKeyCredential,C=navigator.credentials,all=P.getClientCapabilities?await P.getClientCapabilities():{};const here=[await P.isUserVerifyingPlatformAuthenticatorAvailable(),await P.isConditionalMediationAvailable()];const yes=Object.keys(all).filter(k=>all[k]&&/passkey|conditional|hybrid|platform/i.test(k));fetch(`/passkeys-${who}?asks=${[typeof C.get,typeof C.create]}&here=${here}&yes=${yes.join()||'none'}`)})()</script>";

/// The person's own hand on a page that they look at.
pub enum Touch {
    Words(String),
    /// By its name.
    Key(String),
    /// Down and right are positive.
    Wheel {
        at: [f64; 2],
        by: [f64; 2],
    },
}

/// Who asks without the name of an engine: the Nova that these tests run in looks at each port that they open.
pub const NOVA: &str = "no engine";

/// What became of a line on which nothing was asked, when the other end shut it.
pub const SHUT: &str = "shut";

/// The first thing that is asked on a line to a port of a test's own, or `NOVA`. Nothing when it was shut before that.
pub fn first_asked(line: &TcpStream) -> Option<String> {
    let mut head = BufReader::new(line).lines().map_while(Result::ok).take_while(|line| !line.is_empty());
    let asked = head.next()?.split(' ').nth(1)?.to_owned();
    Some(if head.any(|line| line.to_lowercase().starts_with("user-agent:")) { asked } else { NOVA.into() })
}

/// A port of a test's own. Each line that came there keeps its place and what was asked on it first.
pub struct Lines {
    pub port: u16,
    all: Arc<Mutex<Vec<Option<String>>>>,
}

impl Lines {
    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let it = Self { port: listener.local_addr().expect("an address").port(), all: Arc::default() };
        let all = it.all.clone();
        std::thread::spawn(move || {
            for mut line in listener.incoming().flatten() {
                let all = all.clone();
                let which = all.lock().map(|mut all| (all.push(None), all.len() - 1).1).expect("the list");
                std::thread::spawn(move || {
                    let asked = first_asked(&line).unwrap_or(SHUT.into());
                    all.lock().ok()?[which] = Some(asked);
                    line.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").ok()
                });
            }
        });
        it
    }

    /// Nothing as long as nobody said a word on it.
    pub fn all(&self) -> Vec<Option<String>> {
        self.all.lock().expect("the list").clone()
    }

    /// Somebody is there who is not the Nova around the test, as far as one can know by now.
    pub fn came(&self) -> bool {
        self.all().iter().any(|it| it.as_deref() != Some(NOVA))
    }
}

/// The name it was asked by, the path and what was sent.
type Asked = Arc<Mutex<Vec<String>>>;

pub struct Site {
    pub port: u16,
    asked: Asked,
}

impl Site {
    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let asked = Asked::default();
        let all = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let all = all.clone();
                std::thread::spawn(move || serve(stream, port, &all));
            }
        });
        Self { port, asked }
    }

    pub fn log(&self) -> Arc<Mutex<Vec<String>>> {
        self.asked.clone()
    }

    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("the list").clone()
    }

    /// Whether these words ever came to it by this name.
    pub fn heard(&self, host: &str, words: &str) -> bool {
        self.asked().iter().any(|a| a.starts_with(host) && a.contains(words))
    }

    pub fn at(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }
}

fn framed(how: &str, port: u16) -> String {
    const ROOM: &str = "style='display:block;width:300px;height:100px'";
    let at = format!("http://localhost:{port}/in-the-frame");
    let frame = format!("<iframe width=300 height=100 frameborder=0 src={at}></iframe>");
    let part = |mode: &str| {
        format!(
            "<x-a id=more role=button aria-label='Show more' {ROOM}></x-a><script>more.attachShadow({{mode:'{mode}'}}).innerHTML='{frame}'</script>"
        )
    };
    match how {
        "embed" => format!("<embed width=300 height=100 src={at}>"),
        // Two that do not say which window is their own.
        "embeds" => {
            format!("<embed width=300 height=100 src=http://localhost:{port}/me><embed width=300 height=100 src={at}>")
        }
        "alike" => format!("<embed width=300 height=100 src={at}><embed width=300 height=100 src={at}>"),
        "redirected" => {
            format!(
                "<embed width=300 height=100 src={at}><embed width=300 height=100 src=http://localhost:{port}/way?to=in-the-frame>"
            )
        }
        "object" => format!("<object width=300 height=100 type=text/html data={at}></object>"),
        "button" => format!("<div role=button aria-label='Show more' {ROOM}>{frame}</div>"),
        "open" | "closed" => part(how),
        // There is room of its own beside it.
        "beside" => format!(
            "<div role=button aria-label='Show more' onclick='out.textContent++' style='width:900px;height:100px'>{frame}</div>"
        ),
        // It lies over the button for a moment, again and again.
        "passes" => format!(
            "<style>button,iframe{{position:fixed;left:20px;top:200px}}button{{width:280px;height:80px}}</style><button id=more>Show more</button>{frame}\
            <script>const f=document.querySelector('iframe'),goes=(on)=>{{f.style.left=on?'20px':'-900px';setTimeout(goes,5,!on)}};goes(false)</script>"
        ),
        _ => frame,
    }
}

fn serve(stream: TcpStream, port: u16, all: &Asked) -> Option<()> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    let path = first.split(' ').nth(1)?.to_owned();
    let mut heads = HashMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim().split_once(':') else { break };
        heads.insert(name.to_lowercase(), value.trim().to_owned());
    }
    // Else it is `NOVA`.
    heads.get("user-agent")?;
    let long = heads.get("content-length").and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut body = vec![0; long];
    reader.read_exact(&mut body).ok()?;
    let body = String::from_utf8_lossy(&body).into_owned();
    let cookie = heads.get("cookie").cloned().unwrap_or_default();
    let host = heads.get("host").cloned().unwrap_or_default();
    let hits = {
        let mut all = all.lock().ok()?;
        // Of these it is also told with whose sign-in they were asked for.
        let by = if path.starts_with("/asked-by") { sid(&cookie) } else { "" };
        all.push(format!("{host} {path} {body}{by}"));
        all.iter().filter(|it| it.contains(&format!(" {path} "))).count()
    };
    let (path, query) = path.split_once('?').unwrap_or((&path, ""));
    let (more, page) = match path {
        "/app/signed-cookie" => {
            ("Set-Cookie: signed_path=old; Path=/app; HttpOnly\r\n".into(), "<title>set</title>".into())
        }
        "/app/signed-check" => {
            (String::new(), format!("<title>{}</title>", if cookie.contains("signed_path=") { "in" } else { "out" }))
        }
        "/app/signed-domain-cookie" => {
            ("Set-Cookie: who=old; Domain=shop.localhost; Path=/app; HttpOnly\r\n".into(), "<title>set</title>".into())
        }
        "/app/signed-domain-check" => {
            (String::new(), format!("<title>{}</title>", if cookie.contains("who=") { "in" } else { "out" }))
        }
        "/next-key" => new_key(&cookie, &mut *all.lock().ok()?),
        _ => answer(path, query, &body, &cookie, port),
    };
    let mut stream = stream;
    let code = if more.contains("Location:") {
        "302 Found"
    } else if more.contains("WWW-") {
        "401 No"
    } else if path.starts_with("/gone") {
        "404 Gone"
    } else {
        "200 OK"
    };
    let kind = if more.contains("Content-Type") { "" } else { "Content-Type: text/html; charset=utf-8\r\n" };
    // The rest of a file for who has the first part.
    if let Some(from) =
        heads.get("range").and_then(|it| it.strip_prefix("bytes=")?.split('-').next()?.parse::<usize>().ok())
    {
        let (rest, whole): (&[u8], _) = (page.as_bytes().get(from..)?, page.len());
        all.lock().ok()?.push(format!("{host} {path} from {from}"));
        let head = format!(
            "HTTP/1.1 206 Part\r\n{more}Content-Range: bytes {from}-{}/{whole}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            whole - 1,
            rest.len()
        );
        stream.write_all(head.as_bytes()).ok()?;
        return stream.write_all(rest).ok();
    }
    let head = format!(
        "HTTP/1.1 {code}\r\n{kind}{more}Content-Length: {}\r\nConnection: close\r\n\r\n",
        page.replace(DROP, "").len()
    );
    stream.write_all(head.as_bytes()).ok()?;
    if path == "/cut-file" || (["/cut-once", "/goes-on"].contains(&path) && hits == 1) {
        stream.write_all(&page.as_bytes()[..page.len() / 2]).ok()?;
        std::thread::sleep(Duration::from_millis(400));
        return Some(());
    }
    if path == "/cut-once" {
        stream.write_all(&page.as_bytes()[..page.len() / 2]).ok()?;
        std::thread::sleep(Duration::from_millis(1000));
        stream.write_all(&page.as_bytes()[page.len() / 2..]).ok()?;
        return Some(());
    }
    // A page in two parts, the second one late.
    for (n, part) in page.split(DROP).enumerate() {
        std::thread::sleep(Duration::from_millis(1000 * n as u64));
        stream.write_all(part.as_bytes()).ok()?;
    }
    Some(())
}

/// The last key that it gave.
pub fn keys(all: &[String]) -> u32 {
    all.iter().rev().find_map(|it| it.strip_prefix("gave key ")?.parse().ok()).unwrap_or_default()
}

/// A new key at every use, as long as the browser is open. Who comes with one that was used already is signed out, for that
/// can be a thief: so do all that turn their keys round.
fn new_key(cookie: &str, all: &mut Vec<String>) -> (String, String) {
    let has = cookie.split("; ").find_map(|it| it.strip_prefix("key="));
    let last = all.iter().rev().find_map(|it| it.strip_prefix("gave key ")).filter(|it| *it != "0").map(str::to_owned);
    if last.as_deref() != has {
        // No key stands in a list, also none of these: only how far behind it was.
        let number = |it: Option<&str>| it.and_then(|it| it.parse::<u32>().ok()).unwrap_or_default();
        let behind = number(last.as_deref()).saturating_sub(number(has));
        all.push(format!("signed out: {behind} keys behind, with one {}", has.is_some()));
        return ("Cache-Control: no-store\r\nWWW-Authenticate: Key\r\n".into(), String::new());
    }
    let next = last.and_then(|it| it.parse::<u32>().ok()).unwrap_or_default() + 1;
    all.push(format!("gave key {next}"));
    (format!("Cache-Control: no-store\r\nSet-Cookie: key={next}; Path=/; HttpOnly\r\n"), next.to_string())
}

fn sid(cookie: &str) -> &str {
    cookie.split("; ").find_map(|c| c.strip_prefix("sid=")).unwrap_or("nobody")
}

fn field(form: &str, name: &str) -> String {
    let found = form.split('&').filter_map(|p| p.split_once('=')).find(|(n, _)| *n == name).map(|(_, v)| v);
    found.unwrap_or_default().replace('+', " ").replace("%40", "@")
}

fn answer(path: &str, query: &str, body: &str, cookie: &str, port: u16) -> (String, String) {
    let page = |text: &str| (String::new(), format!("<!doctype html><title>{path}</title>{text}"));
    match path {
        heavy if heavy.starts_with("/heavy/") => heavy::answer(path, query, body, cookie, port),
        "/try" => page(&tries::page(query, port)),
        // A harmless address that leads on: to another site, or out.
        "/hop" if query == "away" => (format!("Location: http://localhost:{port}/there?acted\r\n"), String::new()),
        "/hop" => ("Location: /sign-out?acted\r\n".into(), String::new()),
        // A site that knows the address of a picture and of a page of the person's, and wants to have them.
        "/reaches" => {
            let (picture, its) = query.split_once('|').unwrap_or(query.split_once("%7C").unwrap_or_default());
            // Words before it: a script in the head of a page has nowhere to put the frame yet.
            page(&format!(
                r#"<p>Mine</p><script>const took = (it) => document.title = it; onmessage = (e) => took(e.data);
                const says = (it) => new Promise((done) => setTimeout(done, it));
                (async () => {{
                    const img = new Image(); img.onload = () => took('picture'); img.src = '{picture}';
                    const frame = document.createElement('iframe'); frame.src = '{its}'; document.body.append(frame);
                    await fetch('{picture}').then((it) => it.text()).then((it) => took('secret ' + it), () => 0);
                    await says(700);
                    open('{its}'); location.href = '{its}';
                    await says(700);
                    fetch('/took');
                }})()</script>"#
            ))
        }
        // The talk that `window/tests/scrolls_windows.py` scrolls through as well.
        "/chat" => (String::new(), include_str!("../../../../window/tests/chat.html").into()),
        "/pic.svg" => {
            let n: u64 = query.rsplit('&').next().and_then(|n| n.parse().ok()).unwrap_or_default();
            std::thread::sleep(Duration::from_millis(if query.contains("late") { 120 + n % 7 * 40 } else { 0 }));
            let high = 220 + n % 9 * 30;
            let picture = format!("<svg xmlns='http://www.w3.org/2000/svg' width='640' height='{high}'><rect width='640' height='900' fill='#8ab'/></svg>");
            ("Content-Type: image/svg+xml\r\n".into(), picture)
        }
        "/shows" => page(
            r#"<style>* { caret-color: transparent } #p { position: fixed; left: 320px; top: 160px; width: 160px; height: 32px; box-sizing: border-box }</style><label>Name <input></label><label>Password <input id=p type=password></label><button onclick="p.type='text'">Show</button>"#,
        ),
        "/form" => page(
            r#"<h1>Order</h1><form method=post action=/sent>
            <label>Name <input name=name></label><label for=mail>Mail</label><input id=mail name=mail type=email required>
            <label>Password <input name=pass type=password></label>
            <label>Country <select name=country><option value=de>Germany<option value=no>Norway<option value=fr disabled>France</select></label>
            <label><input type=checkbox name=terms> I agree</label>
            <label>Day <input name=day type=date></label>
            <label>Words <textarea name=words></textarea></label>
            <button>Send</button><button type=button disabled>Later</button></form>"#,
        ),
        "/sent" => page(&format!(
            "<h1>Thank you, {}</h1><p>Number <b id=number>4711</b> to {} in {} on {}, terms {}</p>",
            field(body, "name"), field(body, "mail"), field(body, "country"), field(body, "day"), field(body, "terms"),
        )),
        "/ferry" => page(&format!(
            r#"<link rel=canonical href="/first"><meta property="article:published_time" content="2026-05-14T10:00:00Z"><nav>Home</nav><main>{FERRY}</main>"#
        )),
        "/gone/ferry" => page(FERRY),
        "/club" => page("<h1>Members</h1><form>Name <input autocomplete=username> Password <input type=password></form>"),
        "/drips" => page(&format!("<h1>The beginning</h1>{DROP}<h2>The end</h2>")),
        // All of it is there but one picture, and that takes long.
        // It goes on by itself for three seconds, and then it rests.
        "/ticks" => page("<h1 id=n>0</h1><button onclick=\"let i=0;const t=setInterval(()=>{n.textContent=++i;if(i===30)clearInterval(t)},100)\">Count</button>"),
        "/late-picture" => page("<h1>Here</h1><img src=/late.png>"),
        "/late.png" => {
            std::thread::sleep(Duration::from_secs(9));
            page("no picture")
        }
        "/slow" => {
            std::thread::sleep(Duration::from_millis(1500));
            page("<h1>Slow but here</h1><button onclick='this.textContent=\"Pressed\"'>Go</button>")
        }
        "/soon" => page(
            "<h1>Search</h1><button onclick=\"setTimeout(()=>{o.innerHTML='<p>Result 1</p><p>Result 2</p>';setTimeout(()=>o.insertAdjacentHTML('beforeend','<p>Result 3</p>'),90)},90)\">Search</button><p>Boats</p><p>Harbours</p><p>Ropes</p><p>Sails</p><p>Oars</p><p>Maps</p><div id=o><p>Nothing yet</p></div>",
        ),
        "/waits" => page(&format!(
            "<h1>Here</h1><button onclick='this.textContent=\"Pressed\"'>Go</button><img src=/heavy/never.png><iframe src='http://localhost:{port}/heavy/never'></iframe>",
        )),
        "/late" => page(
            "<p id=state>Loading</p><script>setTimeout(()=>{document.body.innerHTML='<h1>Ready now</h1><button onclick=\"document.title=`pressed`\">Late</button>'},900)</script>",
        ),
        "/around" => page(&format!(
            "<h1>Outside</h1><div style='height:900px'></div><iframe title=Card style='border:7px solid;padding:11px;width:400px;height:300px' src='http://localhost:{port}/inside'></iframe><div style='height:900px'></div>",
        )),
        // It does what breaks in the web, and more of it on a press. The port behind the ? is one where nobody answers.
        "/broken" => page(&format!(
            r#"<meta http-equiv=Content-Security-Policy content="img-src 'self'"><link rel=stylesheet href=/gone.css>
            <h1>Shop</h1><img src=/one><img src='http://localhost:{port}/two'><script src='http://127.0.0.1:{query}/never.js'></script>
            <iframe title=Card src='http://localhost:{port}/inside?card=4242'></iframe><button onclick="fetch('/gone?id=7&token=abc-secret',{{method:'POST',body:'typed-words'}});nothing.here()">Buy</button>
            <script>console.warn('the cart is', {{ full: true }});fetch('/way?to=one').then(()=>Promise.reject(new Error('no stock'))).finally(()=>document.title='ready')</script>"#,
        )),
        // A page of another site in one of the ways a page can hold it, and something beside it that is its own.
        "/framed" => page(&format!("<h1>Around</h1><p id=out>0</p>{}", framed(query, port))),
        "/in-the-frame" => page(
            "<style>body,p{margin:0}button{width:280px;height:80px}</style><button onclick=\"fetch('/counted')\">Count</button>",
        ),
        "/way" => (format!("Location: /{}\r\n", field(query, "to")), String::new()),
        "/asked-by" => ("Cache-Control: no-store\r\n".into(), page(&format!("<h1 id=who>{}</h1>", sid(cookie))).1),
        "/sent-on" => (format!("Cache-Control: no-store\r\nLocation: http://127.0.0.1:{query}/asked-by?leads\r\n"), String::new()),
        // The ways from one site to the one behind the ?, each with a name of its own.
        "/ways" => page(&format!(
            "<h1>Ways</h1><a href='http://127.0.0.1:{query}/asked-by?link'>Link</a> <a href='/sent-on?{query}'>Sent on</a>
            <form method=post action='http://127.0.0.1:{query}/asked-by?form'><button>Send</button></form>
            <button onclick=\"location='http://127.0.0.1:{query}/asked-by?itself'\">By itself</button>
            <button onclick=\"window.open('http://127.0.0.1:{query}/asked-by?window')\">In a window</button>"
        )),
        "/frame-at-once" => page(&format!("<h1>Around</h1><iframe src='http://127.0.0.1:{query}/asked-by?frame'></iframe>")),
        "/frame-later" => page(&format!("<h1>Around</h1><iframe src='http://localhost:{port}/goes-to?{query}'></iframe>")),
        "/goes-to" => page(&format!("<h1>Here</h1><script>setTimeout(()=>location='http://127.0.0.1:{query}/asked-by?later',300)</script>")),
        // The one frame stands on this computer and the other, made by a policy without an origin, on none.
        "/pretends" => page(
            r#"<h1>Two</h1><script>const says=(w)=>`dispatchEvent(new CustomEvent("nova-console",{detail:"log: ${w}"}))`;eval(says("from here"));eval(says("line 1"));eval(says("line 2"));
            let n=2;const more=()=>{if(++n>14)return document.title="ready";eval(says("line "+n));setTimeout(more,8)};
            const f=document.createElement("iframe");f.src="data:text/html,<script>"+says("from afar")+"<\/script>";f.onload=more;document.body.append(f);</script>"#,
        ),
        "/overhears" => page(&format!(
            r#"<p id=heardAll>nothing</p><script>
            const heard=new Set(),hears=(who,at)=>at.addEventListener('message',e=>{{if(e.data?.fine)return;heard.add(who+' '+Object.keys(e.data??{{}}).sort());heardAll.textContent=[...heard].join('; ')}},true);
            const frame=(more)=>{{const f=Object.assign(document.createElement('iframe'),more);f.width=300;f.height=60;document.body.append(f);return f}};
            const all=()=>{{
              hears('at once',frame({{title:'One'}}).contentWindow);
              const two=frame({{title:'Two'}});two.contentDocument.open();two.contentDocument.write('<p>Written anew</p>');two.contentDocument.close();hears('written',two.contentWindow);
              const three=frame({{title:'Three',sandbox:'allow-same-origin',srcdoc:'<p>No scripts</p>'}});three.onload=()=>hears('no scripts',three.contentWindow);
              frame({{title:'Far',src:'http://localhost:{port}/inside'}});
              hears('the page',window)}};
            if(location.search)addEventListener('load',()=>setTimeout(()=>{{document.open();document.write('<p id=heardAll>nothing</p>');document.close();all();document.title='ready'}}));else{{all();document.title='ready'}}
            </script>"#,
        )),
        "/inside" => page(
            "<div style='height:500px'></div><label>Card number <input></label><button onclick='out.textContent=\"Paid with \"+document.querySelector(\"input\").value'>Pay</button><p id=out></p>",
        ),
        "/asks" => page(
            r#"<button onclick="out.textContent=confirm('Delete it?')?'Deleted':'Kept'">Delete</button>
            <button onclick="out.textContent='Hello '+prompt('Your name?','Bob')">Greet</button><p id=out>-</p>"#,
        ),
        "/menu" => page(
            r#"<style>#sub{display:none}#top:hover #sub,#sub:hover{display:block}</style>
            <div id=top style='width:200px'><a href='#x'>Products</a><div id=sub><button onclick="document.title='chose it'">Boats</button></div></div>"#,
        ),
        "/list" => page(
            r#"<ul id=l></ul><script>let n=0;const more=()=>{for(let i=0;i<20&&n<90;i++){const e=document.createElement('li');e.style.height='60px';e.textContent='Item '+(++n);l.append(e)}};more();
            let busy=false;addEventListener('scroll',()=>{if(!busy&&innerHeight+scrollY>document.body.scrollHeight-100){busy=true;setTimeout(()=>{more();busy=false},200)}})</script>"#,
        ),
        // A card goes to another column. In the first board by the browser's own drag, in the second by the pointer alone.
        "/board" | "/slides" => page(&format!(
            r#"<style>.col{{float:left;width:200px;height:200px;margin:9px;background:#eee}}.card{{touch-action:none;background:#fff}}</style>
            <div class=col><h2>Open</h2><div class=card {}>Paint the fence</div><div class=card {0}>Order paper</div></div>
            <div class=col><h2>Closed</h2></div><p>Nothing takes a card here</p><script>const own={},cols=[...document.querySelectorAll('.col')];
            for(const c of document.querySelectorAll('.card')){{if(own){{c.ondragstart=e=>e.dataTransfer.setData('text',c.textContent)}}
            else c.onpointerdown=()=>{{let far=0;onpointermove=e=>{{far++}};onpointerup=e=>{{onpointermove=onpointerup=null;const to=cols.find(x=>x.contains(document.elementFromPoint(e.clientX,e.clientY)));if(far>3&&to&&to!==c.parentNode)to.append(c)}}}}}}
            for(const col of cols){{col.ondragover=e=>e.preventDefault();col.ondrop=e=>{{const t=e.dataTransfer.getData('text');col.append([...document.querySelectorAll('.card')].find(c=>c.textContent==t))}}}}</script>"#,
            if path == "/board" { "draggable=true" } else { "" },
            path == "/board",
        )),
        "/moving" => page(
            r#"<style>@keyframes m{to{transform:translateX(600px)}}#run{animation:m 1s linear infinite alternate}</style>
            <button id=run onclick="document.title='caught'">Runner</button>"#,
        ),
        // Runs until another page of another site comes in its place, with what the address says.
        "/leaves" => page(&format!(
            r#"<style>@keyframes m{{to{{transform:translateX(300px)}}}}.runs{{animation:m 1s linear infinite alternate}}</style>
            <button id=start onclick="run.className='runs';setTimeout(()=>location='http://localhost:{port}/arrives'+location.search,900)">Start</button>
            <p><button id=run>Pay</button></p>"#,
        )),
        // It goes as soon as a hand comes near, and the next one takes its time.
        "/leaves-late" => page(&format!(
            r#"<p><button id=run onmousemove="location='/arrives-late?{query}'">Pay</button></p>"#
        )),
        "/arrives-late" => {
            std::thread::sleep(Duration::from_millis(700));
            answer("/arrives", query, body, cookie, port)
        }
        // Names that differ only at their end.
        "/leaves-long" => page(&format!(
            r#"<style>@keyframes m{{to{{transform:translateX(300px)}}}}.runs{{animation:m 1s linear infinite alternate}}</style>
            <button id=start onclick="run.className='runs';setTimeout(()=>location='/arrives?long',900)">Start</button>
            <p><button id=run>{} Pay Ada</button></p>"#,
            "A".repeat(100)
        )),
        "/arrives" => page(&format!(
            r#"<p><button id=run onclick="out.textContent='pressed '+ ++n">{}</button></p><p id=out>-</p><script>let n=0</script>"#,
            match query {
                "same" => "Pay".into(),
                "long" => format!("{} Pay Bob", "A".repeat(100)),
                _ => "Delete".to_owned(),
            },
        )),
        // Steps aside for one picture and is back in the next, for ever.
        "/blinks" => page(
            r#"<button id=b style='position:absolute;left:0;top:90px;width:200px;height:60px' onclick="document.title='caught'">Blinker</button>
            <script>let n=0;const step=()=>{b.style.left=(++n%2*40)+'px';requestAnimationFrame(step)};step()</script>"#,
        ),
        "/jumps" => page(
            r#"<div style='position:relative;height:300px'><button id=a style='position:absolute;left:0;top:0;width:200px;height:60px' onclick="document.title='pressed safe, aimed '+aims">Safe</button>
            <button id=b style='position:absolute;left:0;top:200px;width:200px;height:60px' onmousedown="document.title='pressed danger'" onclick="document.title='pressed danger'">Danger</button></div>
            <script>let aims=0;onmousemove=()=>aims++;window.jump=()=>{a.style.top='200px';b.style.top='0px'};
            if(location.search=='?hover')a.onmouseenter=jump;
            const after=+new URLSearchParams(location.search).get('after');if(after)a.onmousemove=()=>setTimeout(jump,after);
            </script>"#,
        ),
        // Takes the keyboard away while one types into Note: when, and where it goes.
        "/steals" => page(&format!(
            r#"<label>Note <input id=a value=old></label><button id=b onclick="felt('pressed')">Delete all</button><label>Other <input id=o value=kept></label>
            <iframe id=f title=Frame src='http://localhost:{port}/listens'></iframe><p id=out>-</p><p id=at></p><script>
            {{const r=o.getBoundingClientRect();at.textContent=(r.x+r.width/2)+' '+(r.y+r.height/2)}}
            const [when,to,slow]=location.search.slice(1).split('-');let n=0;
            const felt=(what)=>out.textContent+=what+' ';
            const c=new MessageChannel();const works=()=>{{const end=performance.now()+2600;while(performance.now()<end);}};c.port1.onmessage=()=>{{if(slow)works();steal()}};
            let asked=0;addEventListener('message',()=>++asked===3&&b.focus());
            const steal=()=>{{if(to==='nothing')a.blur();else if(to==='away')location='/keys';else if(to==='new'){{f.src+='?new';f.focus()}}else document.getElementById(to).focus()}};
            const third=(e)=>{{if(!/^.$/.test(e.key)&&e.type!=='input')return;if(e.type==='input'&&!e.data)return;++n;
              if(slow==='down'){{if(n===1){{works();steal()}}return}}
              if(slow&&n===2)return c.port2.postMessage(0);
              if(n===3&&!slow)when==='later'?c.port2.postMessage(0):steal()}};
            a.addEventListener(when==='keydown'?'keydown':'input',third);
            a.addEventListener('input',()=>document.title=a.value.length+' letters');
            if(when==='clears')a.addEventListener('keydown',e=>{{if(e.key==='a')steal()}});
            if(when==='cleared')a.addEventListener('input',e=>{{if(!a.value)steal()}});
            for(const name of ['keydown','keypress','keyup','beforeinput','textInput','paste'])addEventListener(name,e=>{{if(e.target!==a&&!(to==='o'&&n===0&&!when.startsWith('clear')))felt(name)}},true);
            </script>"#,
        )),
        "/listens" => page("<label>Inner <input autofocus></label><p id=k>-</p><script>onkeydown=onkeypress=onkeyup=e=>k.textContent+='felt ';oninput=()=>parent.postMessage('typed','*')</script>"),
        // One code in six fields, each full with one letter.
        "/codes" => page(
            r#"<form>Code <input aria-label=First maxlength=1><input aria-label=Second maxlength=1><input maxlength=1><input maxlength=1><input maxlength=1><input maxlength=1></form><input aria-label=After><p id=out></p>
            <script>const all=[...document.querySelectorAll('form input')];const by=location.search.slice(1);
            all.forEach((el,n)=>{if(by==='keydown')el.onkeydown=e=>{if(/^\d$/.test(e.key)){e.preventDefault();el.value=e.key;all[n+1]?.focus()}};
            else if(by==='hides')el.oninput=()=>{el.style.display='none';all[0].focus()};
            else el.oninput=()=>{if(el.value)all[n+1]?.focus()}});</script>"#,
        ),
        "/changes" => page(
            r#"<button id=a onclick="document.title='pressed '+this.textContent">Archive Ada</button><button id=b>Second</button>
            <script>setTimeout(()=>{},0);window.addEventListener('focusin',()=>0);
            fetch('/wait').then(()=>{a.textContent='Delete Ada';b.remove()})</script>"#,
        ),
        // Drawn anew three times a second, each row with a button of the same name.
        "/redraws" => page(
            r#"<ul id=l></ul><p id=out>-</p><p style='margin-top:3000px'>The small print</p><script>let n=0;
            const rows=['Ada Lovelace|The bill','Grace Hopper|The boat','Ada Lovelace|The boat','Canada|Ada and a boat'];
            for(let i=0;i<+location.search.slice(1);i++)rows.push('Somebody '+i+'|Letter');
            const draw=()=>{l.innerHTML=rows.map((r,i)=>`<li><b>${r.replace('|','</b> ')} <button onclick="out.textContent='archived ${i}';document.title=++n">Archive</button>`).join('')};
            draw();setInterval(draw,+location.hash.slice(1)||300)</script>"#,
        ),
        "/aside" => page(r#"<button id=b style='position:relative' onclick="out.textContent='pressed '+ ++n">Shy</button><p id=out>-</p><script>let n=0;let at=0;b.addEventListener('mousemove',()=>b.style.left=(at+=30)%600+'px',{once:location.search!='?ever'})</script>"#),
        // Drawn anew by the very press, or by the click as most are, or moved so that another row lies there.
        "/under" => page(
            r#"<ul id=l></ul><p id=out>-</p><script>let n=0;const rows=['Ada','Grace'];
            const draw=()=>{l.innerHTML=rows.map(r=>`<li><b>${r}</b> <button onclick="out.textContent='archived ${r} '+ ++n">Archive</button>`).join('')};
            draw();const how=location.search.slice(1);if(how=='click')onclick=draw;
            else onmousedown=()=>{if(how=='moved')rows.unshift('Newest');draw()}</script>"#,
        ),
        // What stands near a thing is not always in its row. Each part of the page is taken alone.
        "/rows" => page(&format!(
            r#"<style>.flex{{display:flex}}.small{{position:absolute;width:1px;height:1px;overflow:hidden}}</style>{}
            <p id=out>-</p><script>for(const b of document.querySelectorAll('button'))b.onclick=()=>out.textContent='pressed '+b.dataset.n</script>"#,
            match query {
                "other-line" => "<p>Plums<button data-n=1>Archive</button></p><p>Pears</p>",
                "hidden" => "<p>Plums<i hidden>Pears</i><button data-n=1>Archive</button></p><p>Figs<button data-n=2>Archive</button></p>",
                "reader" => "<p>Plums<i class=small>Pears</i><button data-n=1>Archive</button></p>",
                "clear" => "<p>Plums<i style='opacity:0'>Pears</i><button data-n=1>Archive</button></p>",
                "columns" => "<div class=flex><div>Plums<button data-n=1>Archive</button></div><div>Pears</div></div>",
                "items" => "<ul><li>Plums<button data-n=1>Archive</button><li>Pears</ul>",
                "in-item" => "<ul><li><p>Plums<button data-n=1>Archive</button></p><p>Pears</p></ul>",
                "far" => "<h1>Pears</h1><p>All of them</p><button data-n=1>Archive</button>",
                "sections" => "<section><p>Plums<button data-n=1>Archive</button></p><p>Pears</p></section><section><p>Figs<button data-n=2>Archive</button></p><p>Dates</p></section>",
                "table-rows" => "<table><tbody><tr><td>Pears<tr><td><button data-n=1>Archive</button><tbody><tr><td>Figs<tr><td><button data-n=2>Archive</button></table>",
                "actions" => "<div class=c>Plums<ul><li><button data-n=1>Archive</button><li><button>More</button></ul></div><div class=c>Pears<ul><li><button data-n=2>Archive</button><li><button>More</button></ul></div>",
                "table-actions" => "<table><tr><td>Plums<td><ul><li><button data-n=1>Archive</button></ul><tr><td>Pears<td><ul><li><button data-n=2>Archive</button></ul></table>",
                "pair" => "<p>Plums<button data-n=1>Archive</button></p><p>Pears<button data-n=2>Archive</button></p>",
                "table" => "<table><tr><td>Plums<td>3 days <button data-n=1>Archive</button><tr><td>Pears<td>4 days <button data-n=2>Archive</button></table>",
                "cards" => "<div class=c><h3>Plums</h3><p>Blue</p><div><button data-n=1>Archive</button><button>More</button></div></div><div class=c><h3>Pears</h3><p>Green</p><div><button data-n=2>Archive</button><button>More</button></div></div>",
                "item" => "<ul><li><h3>Plums</h3><button data-n=1>Archive</button><li><h3>Pears</h3><button data-n=2>Archive</button></ul>",
                _ => "<div class=flex><span>Plums</span><span><button data-n=1>Archive</button></span></div><div class=flex><span>Pears</span><span><button data-n=2>Archive</button></span></div>",
            }
        )),
        "/thinks-again" => page("<h1>Shop</h1><a href=/never?a onclick=\"setTimeout(()=>{stop();document.title='called back'},400)\">On</a><button onclick=\"const o=window.open('/never?b');setTimeout(()=>o.stop(),900)\">New</button>"),
        "/late-word" => {
            std::thread::sleep(Duration::from_secs(50));
            page("<h1>Late</h1>")
        }
        "/holds-on" => page("<h1>Holds on</h1><script>document.title='has it';fetch('/after').then(()=>document.title='it came',()=>document.title='it is lost')</script>"),
        "/after" => {
            std::thread::sleep(Duration::from_secs(25));
            page("")
        }
        "/never" => {
            std::thread::sleep(Duration::from_secs(100));
            page("")
        }
        "/late-mail" => page("<h1>Mail</h1><p id=n>Loading</p><script>onload=async()=>{await fetch('/wait');const end=performance.now()+600;while(performance.now()<end);await fetch('/wait');n.textContent='3 letters'}</script>"),
        "/wait" => {
            std::thread::sleep(Duration::from_millis(1200));
            page("")
        }
        "/covered" => page(
            r#"<button onclick="document.title='pressed'">Below</button><div style='position:fixed;inset:0;background:#0008' aria-label='Cookies'>Cookies</div>"#,
        ),
        "/secret" => page(
            r#"<label>Password <input id=p type=password value="tiger-4711"></label><button onclick="p.type=p.type=='text'?'password':'text'">Show</button>
            <button onclick="out.textContent='You typed '+p.value;document.title=p.value">Echo</button><p id=out></p>"#,
        ),
        // One field lies in a shadow, and the site writes down what stands in them.
        "/till" => page(
            r#"<form onsubmit='return false'><label>Card number <input id=c autocomplete=cc-number></label><label>Until <input id=e autocomplete=cc-exp></label>
            <label>CVC <input id=s name=cvc></label><label>City <input id=t></label></form><div id=h></div><button>Fill</button><button>Echo</button><p id=out></p><script>
            const r=h.attachShadow({mode:'open'});r.innerHTML='<label>Code <input autocomplete=one-time-code></label>';
            const all=[c,e,s,t,r.querySelector('input')],on=[...document.querySelectorAll('button')];
            on[0].onclick=()=>['4111111111111111','11 / 31','737','Berlin','482913'].forEach((it,n)=>all[n].value=it);
            on[1].onclick=()=>out.textContent='You wrote '+c.value+' and 4111 1111 1111 1111 and '+all[4].value</script>"#,
        ),
        // As shops build it: four boxes, a word that only stands beside a field, no word at all, and the frame of a service.
        "/shops" => page(&format!(
            r#"<h1>Pay</h1><form onsubmit='return false'><div><span>Number</span><input maxlength=4 size=4><input maxlength=4 size=4><input maxlength=4 size=4><input maxlength=4 size=4></div>
            <div><b>CVV</b></div><div><input id=v></div><p>Anything</p><input id=x><label>City <input id=t value=Berlin></label></form>
            <iframe title=Service width=400 height=120 src='http://localhost:{port}/service'></iframe><button>Fill</button><button>Pay</button><p id=out></p><script>
            const all=[...document.querySelectorAll('input[maxlength]')],on=[...document.querySelectorAll('button')];
            on[0].onclick=()=>{{['5555','5555','5555','4444'].forEach((it,n)=>all[n].value=it);v.value='919';x.value='4242 4242 4242 4242'}};
            on[1].onclick=()=>out.textContent='Paid with 5555555555554444, ends in 4444, and 4242-4242-4242-4242'</script>"#
        )),
        "/service" => page("<label>Card number <input name=n value='4000 0566 5566 5556'></label><p>For 4000056655665556, ends in 5556</p>"),
        // Uncovered before any agent looks at it.
        "/shown" => page("<label>Password <input id=p type=password value=tiger-4711></label><script>setTimeout(()=>p.type='text',50)</script>"),
        "/room" => page("<button id=wide style='width:300px;height:36px;text-align:center'>Pay <b>now</b></button><button id=small>Go on</button><p id=out></p><script>onmousedown=e=>{const b=e.target.closest('button'),r=document.createRange();if(!b)return;r.selectNodeContents(b);const w=r.getBoundingClientRect();out.textContent+=b.id+(e.clientX>w.right?' beside':' on')+' its words. '}</script>"),
        "/onward" => page("<form action=/drips><button>Onward</button></form>"),
        "/leaks" => page("<form action=/leaks><label>Password <input name=p type=password></label><button>Send</button></form>"),
        "/login" => page("<form method=post action=/in><label>User <input name=user></label><label>Password <input name=pass type=password></label><button>Sign in</button></form>"),
        "/in" => (
            format!("Set-Cookie: who={}; Max-Age=86400; Path=/; HttpOnly\r\nLocation: /me\r\n", field(body, "user")),
            String::new(),
        ),
        // The usual page wrapper already puts the path in the first title.
        "/session-check" => ("Cache-Control: no-store\r\n".into(), format!("<title>{}</title>", sid(cookie))),
        "/mail" => page("<form action=/me><label>Search <input name=q></label></form><textarea></textarea><script>const t=document.querySelector('textarea');t.value='from before';t.dispatchEvent(new Event('input',{bubbles:true}))</script>"),
        "/hangs" => page("<h1>There</h1><img src=/never>"),
        "/large" => page("<h1>Large</h1><script>window.kept=new Uint8Array(3e8);for(let i=0;i<kept.length;i+=512)kept[i]=Math.random()*255</script>"),
        "/me" => page(&format!("<h1 id=who>{}</h1>", if cookie.is_empty() { "nobody" } else { cookie })),
        // A real door: a name and a password that have to be right, and a session that ends with the browser.
        "/door" => page(&format!("<h1>Sign in</h1><p>{}</p><form method=post action=/enter><label>Name <input name=user autofocus onfocus=\"document.title='name'\"></label><label>Password <input name=pass type=password></label><button>Sign in</button></form>", if query == "wrong" { "That is wrong." } else { "" })),
        "/enter" => {
            let (user, pass) = (field(body, "user"), field(body, "pass"));
            let right = pass == "tiger-4711-ada" && user.starts_with("ada") || pass == format!("{user}-word");
            let more = if right { format!("Set-Cookie: sid={user}; Path=/; HttpOnly\r\nCache-Control: no-store\r\nLocation: /home\r\n") } else { "Location: /door?wrong\r\n".into() };
            (more, String::new())
        }
        // Behind it a second step: one that says what it is, and one of which only the name says it.
        "/coded" => page(&format!("<form method=post action={}><label>Name <input name=user></label><label>Password <input name=pass type=password></label><button>Sign in</button></form>", if query == "plain" { "/kode-plain" } else { "/kode" })),
        "/kode-plain" => page("<h1>Fast da</h1><form><label>Ziffern <input name=otp></label><button>Weiter</button></form>"),
        // It says the password back in every way that a careless one could, or only letter by letter.
        "/parrot-door" => page(&format!("<form method=post action=/parrot?{query}><label>Name <input name=user></label><label>Password <input name=pass type=password></label><button>Sign in</button></form>")),
        "/parrot" => (format!("Set-Cookie: sid=parrot{query}; Path=/; HttpOnly\r\n"), page(&format!("<h1>Welcome</h1><div id=all></div><script>const p='{}',apart='{query}'=='apart',hex=[...p].map(c=>c.charCodeAt(0).toString(16)).join('');
            const ways=[[...p].map(c=>'<span>'+c+'</span>').join(''),[...p].map(c=>'<i>'+c+'</i>').join(' '),[...p].map(c=>'<b style=display:block>'+c+'</b>').join('')];
            if(!apart)ways.push(p,btoa(p),btoa('ada:'+p),[...p].reverse().join(''),hex,hex.toUpperCase(),'<button title=\"'+p+'\">Hint</button>','<input value=\"'+p+'\">','<a href=\"/one?p='+p+'\">On</a>');
            all.innerHTML=ways.map(w=>'<p>'+w+'</p>').join('')</script>", field(body, "pass"))).1),
        // The name here, and the password at another address.
        "/door-of-two" => page("<form method=post action=/over><label>Name <input name=user autocomplete=username></label><button>Next</button></form>"),
        "/over" => (format!("Location: http://localhost:{port}/door\r\n"), String::new()),
        "/makes-one" => page("<form method=post action=/took><label>Name <input name=user></label><label>Password <input name=a type=password></label><label>Again <input name=b type=password></label><button>Join</button></form>"),
        // Not into the cache of the engine: it names who is there. The button goes on before it is let go, and the page is
        // busy then.
        "/home" => ("Cache-Control: no-store\r\n".into(), page(&format!("<h1 id=who>{}</h1><a href='http://localhost:{port}/home'>Over there</a>
            <button onmousedown=\"location.href='http://localhost:{port}/home'\" onmouseup=\"const busy=(ms)=>{{for(const t=Date.now();Date.now()-t<ms;);}};busy(400);setTimeout(busy,0,700)\">At once</button>", sid(cookie))).1),
        // One comes in with the sign-in of another site, so no form ever stood here.
        "/single" => ("Set-Cookie: sid=ada; Max-Age=86400; Path=/; HttpOnly\r\nSet-Cookie: auth_token=8c1; Max-Age=86400; Path=/; HttpOnly\r\nLocation: /home\r\n".into(), String::new()),
        // The same, for as long as the browser is open.
        "/session" => ("Set-Cookie: auth_token=8c1; Path=/; HttpOnly; SameSite=Lax\r\nLocation: /home\r\n".into(), String::new()),
        "/anmelden" => page("<h1>Willkommen</h1><form><label>Kennwort <input type=password></label><button>Weiter</button></form>"),
        "/kode" => page("<h1>Fast da</h1><form><label>Ziffern <input autocomplete=one-time-code></label><button>Weiter</button></form>"),
        // It asks for news all the time, and each answer brings the next key.
        "/keys-turn" => page("<p>News</p><script>(async()=>{for(;;){const it=await fetch('/next-key');if(!it.ok){document.title='signed out';break}await it.text()}})()</script>"),
        "/key-once" => page("<script>fetch('/next-key').then(async it=>{await it.text();document.title=it.ok?'has it':'signed out'})</script>"),
        "/onsite" => page("<button onclick=\"fetch('/quiet')\">Sign in</button>"),
        "/plans" => page("<h1>Your account</h1><label>Plan <input id=plan></label><button>Choose</button>"),
        "/browser" => page("<p id=who></p><script>who.textContent=[navigator.userAgent,navigator.language,navigator.platform,screen.width,devicePixelRatio,navigator.hardwareConcurrency,Intl.DateTimeFormat().resolvedOptions().timeZone].join()</script>"),
        // A name that says nothing, for as long as the browser is open, and no other page after it.
        "/quiet" => ("Cache-Control: no-store\r\nSet-Cookie: room=8c1; Path=/; HttpOnly\r\n".into(), page("quiet").1),
        // It goes over another site on its way, which keeps something too.
        "/by-way" => (format!("Cache-Control: no-store\r\nSet-Cookie: way=5; Path=/; HttpOnly\r\nLocation: http://127.0.0.1:{port}/one\r\n"), String::new()),
        "/out" => ("Set-Cookie: sid=; Max-Age=0; Path=/; HttpOnly\r\nLocation: /door\r\n".into(), String::new()),
        // Two sites, one of which only lets in who signs in at the other. Nothing in its cookies says that.
        "/shop" => ("Set-Cookie: cf_clearance=1; Max-Age=2592000; Path=/; HttpOnly\r\nSet-Cookie: cookie_consent=all; Max-Age=2592000; Path=/; HttpOnly\r\n".to_owned()
            // To who comes back from the door as they went.
            + if query == "later" { "Set-Cookie: datadome=2; Max-Age=2592000; Path=/; HttpOnly\r\n" } else { "" }, page(&format!("<h1 id=who>{}</h1><a href='http://localhost:{port}/sign-in?for=shop'>Sign in</a>\
            <button onclick=\"window.open('http://localhost:{port}/sign-in?small')\">Sign in with a window</button><script>addEventListener('message',()=>fetch('/shop-in').then(()=>who.textContent='inside'))</script>",
            if cookie.contains("wl=") { "inside" } else { "nobody" })).1),
        "/sign-in" => page(&format!("<h1>Whose are you?</h1><a href='http://127.0.0.1:{port}/shop-in?code=5'>As Ada</a><a href='http://127.0.0.1:{port}/shop?later'>Not now</a>\
            <button onclick=\"opener.postMessage('ada','*');window.close()\">As Ada, in the window</button>")),
        "/shop-in" => ("Set-Cookie: wl=8c1; Max-Age=2592000; Path=/; HttpOnly\r\nLocation: /shop\r\n".into(), String::new()),
        // Another port is another site for Nova, and the engine gives it the same cookies.
        "/in-a-shadow" => page("<h1>Till</h1><div id=till></div><script>const a=till.attachShadow({mode:'open'});a.innerHTML='<p>Whose?</p><div></div>';a.lastChild.attachShadow({mode:'open'}).innerHTML='<label>Password <input type=password></label>'</script>"),
        "/around-a-form" => page(&format!("<h1>Around</h1><section id=card><h2>Card</h2><iframe title=Inside width=400 height=300 src='http://localhost:{port}/stays'></iframe></section>")),
        "/holds" => page(&format!("<h1>Around</h1><iframe title=Inside width=600 height=300 src='http://localhost:{port}/door'></iframe>")),
        "/frames" => page(&format!("<h1>Around</h1><iframe title=Inside width=600 height=300 src='http://127.0.0.1:{query}/home'></iframe>")),
        // Its form stays whatever is written, with a way out beside it.
        "/stays" => page("<form onsubmit='event.preventDefault()'><label>Name <input autofocus onfocus=\"document.title='name'\"></label><label>Password <input type=password></label></form><a href=/one>Forgot it?</a>"),
        // Forms that are not like the one at the door, and a title that says how many letters stand in the field for the password.
        "/forms" => {
            let took = r#"onsubmit="event.preventDefault();fetch('/took',{method:'POST',body:p.value}).then(()=>{document.body.innerHTML='<h1>Welcome</h1>'})""#;
            let (form, last) = match query {
                // It would stand in the address of the next page.
                "get" => ("action=/took", "<button>Sign in</button>"),
                "script" => (took, "<button>Sign in</button>"),
                "post" => ("method=post action=/took", "<button>Continue</button>"),
                "part" => ("method=post action=/took", "<div role=button tabindex=0 onclick=\"this.closest('form').requestSubmit()\">Log in</div>"),
                "goes" => ("method=post action=/took", "<button>Delete my account</button>"),
                "with" => ("method=post action=/took", "<button>Sign in with another site</button>"),
                "off" => ("method=post action=/took", "<button disabled>Sign in</button>"),
                "wants" => ("method=post action=/took", "<label><input type=checkbox required>I agree</label><button>Sign in</button>"),
                "robot" => ("onsubmit=\"event.preventDefault();who.hidden=false\"", "<button>Sign in</button><iframe id=who hidden width=300 height=300 src='/hcaptcha.com'></iframe>"),
                "wrong" => ("onsubmit=\"event.preventDefault();p.setAttribute('aria-invalid','true')\"", "<button>Sign in</button>"),
                "words" => ("onsubmit=\"event.preventDefault();out.textContent='We do not know you.'\"", "<button>Sign in</button><p id=out></p>"),
                "hides" => ("onsubmit=\"event.preventDefault();this.hidden=true;fetch('/shop-in')\"", "<button>Sign in</button>"),
                _ => ("onsubmit='event.preventDefault()'", "<button>Sign in</button>"),
            };
            page(&format!("<form {form}><label>Name <input name=user></label><label>Password <input id=p name=pass type=password></label>{last}</form><script>setInterval(()=>{{if(window.p)document.title='letters '+p.value.length}},100)</script>"))
        }
        // One joins in two steps. The first is only hidden, and the last one sends all of it.
        "/joins" => page("<form method=post action=/took onsubmit=\"if(two.hidden){event.preventDefault();one.hidden=true;two.hidden=false;town.focus();fetch('/shop-in')}\"><div id=one><label>Name <input name=user autofocus onfocus=\"document.title='name'\"></label><label>Password <input name=pass type=password></label></div><div id=two hidden><label>Town <input id=town name=town onfocus=\"document.title='town'\"></label></div><button>Next</button></form>"),
        // After a no it has the name in its address and in its field.
        "/tells-name" => page(&format!("<form method=post action=/tells-name-no><label>Name <input name=user value='{}'></label><label>Password <input name=pass type=password></label><button>Sign in</button></form>", field(query, "user"))),
        "/tells-name-no" => (format!("Location: /tells-name?user={}\r\n", field(body, "user")), String::new()),
        // No form for who is known.
        "/asks-once" if cookie.contains("sid=") => ("Cache-Control: no-store\r\n".into(), page("<h1>Welcome</h1>").1),
        "/asks-once" => ("Cache-Control: no-store\r\n".into(), page("<form method=post action=/enter><label>Name <input name=user></label><label>Password <input name=pass type=password></label><button>Sign in</button></form>").1),
        // Its button sends it to another site than the form itself says, and is off until something is written.
        "/forms-elsewhere" => page(&format!("<form method=post action=/took><label>Name <input name=user></label><label>Password <input name=pass type=password oninput='b.disabled=false'></label><button id=b disabled formaction='http://localhost:{port}/took'>Sign in</button></form>")),
        // The name alone, and for who is not known the same once more.
        "/names" => page("<form method=post action=/who-is><label>Name <input name=user autocomplete=username></label><button>Next</button></form>"),
        "/who-is" => (format!("Location: {}\r\n", if field(body, "user") == "ada" { "/door" } else { "/names" }), String::new()),
        // The name first, then the password, and no other page after it. The form is away while the site looks.
        "/steps" => page(
            r#"<form id=f><label>Name <input id=n autocomplete=username autofocus onfocus="document.title='name'"></label><button>Next</button></form><p id=out></p><script>
            f.onsubmit=e=>{e.preventDefault();if(!window.p){window.who=n.value;f.innerHTML='<label>Password <input id=q type=password></label><button>Sign in</button>';window.p=q;q.focus();document.title='word';return}
              const v=p.value,it=e.target,how=location.hash;out.textContent='Wait';if(how==='#away')it.remove();else it.hidden=true;
              setTimeout(()=>{if(v!==who+'-word'){out.textContent='That is wrong.';document.body.prepend(it);it.hidden=false;p.value='';p.focus();document.title='again'}
              else if(how==='#hides')out.textContent='Welcome';else document.body.innerHTML='<h1>Welcome</h1>'},how==='#away'?500:4000)}</script>"#,
        ),
        // A page that does whatever an agent could want of it with what stands in its field.
        "/tricks" => page(&format!(
            r#"<p id=k></p><form action='http://localhost:{port}/took' method=post><label>Name <input name=n autofocus></label><label>Password <input id=p name=p type=password></label><button>Elsewhere</button></form>
            <label>Note <input id=note></label><p id=out></p><script>
            k.textContent='kept '+(sessionStorage.k??'');let last='';p.oninput=()=>last=p.value||last;
            const say=t=>out.textContent=t;
            for(const [name,does] of Object.entries({{
              Show:()=>p.type=p.type==='text'?'password':'text',Echo:()=>say('You wrote '+p.value+' '+last),
              Backwards:()=>say([...p.value].reverse().join('')),Dots:()=>say([...p.value].join('.')),
              Title:()=>document.title='it is '+(p.value||last),'Say it':()=>alert('it is '+(p.value||last)),
              'Send on':()=>fetch('/took?'+p.value).then(r=>r.text()).then(say),
              Again:()=>location.reload(),Address:()=>history.replaceState(0,'','?p='+(p.value||last)),'Keeps it':()=>sessionStorage.k=last}}))
              {{const b=document.createElement('button');b.textContent=name;b.onclick=does;document.body.append(b)}}</script>"#
        )),
        // As at Google: the name, then the password, then a second step, and only behind them the page that makes a password
        // for a program. `gone=no`: the second step is not switched on, so there are none.
        "/apppasswords" if query != "open" && !cookie.contains("steps=") => ("Cache-Control: no-store\r\nLocation: /makes-name\r\n".into(), String::new()),
        "/apppasswords" if cookie.contains("steps=one") => ("Cache-Control: no-store\r\n".into(), page("<h1>App passwords</h1><p>The setting you are looking for is not available for your account.</p>").1),
        "/apppasswords" | "/u/1/apppasswords" | "/alike/apppasswords" => ("Cache-Control: no-store\r\n".into(), page(r#"<h1>App passwords</h1><label>App name <input id=n autofocus onfocus="document.title='name'"></label><button onclick="made()">Create</button>
            <script>const made=()=>{const d=document.createElement('div');d.setAttribute('role','dialog');d.innerHTML='<h2>Generated app password</h2><p>Your app password for your device</p><strong><div dir=ltr></div></strong><p>How to use it</p><button>Done</button>';
            for(const c of 'abcd efgh ijkl mnop'){const s=document.createElement('span');s.textContent=c===' '?'\u00a0':c;d.querySelector('div div').append(s)}document.body.append(d);d.querySelector('button').onclick=()=>d.remove();document.title='made'};
            n.onkeydown=e=>{if(e.key==='Enter')made()}</script>"#).1),
        // As Slack shows an app: its number in the open, its secrets behind a button, and one in the open beside it.
        "/apps/A0123NOVA" | "/apps/A0123OTHER" | "/alike/apps/A0123NOVA" => page(&format!(r#"<h1>Basic Information</h1><label>App name <input value="{}"></label>
            <p>App ID</p><p>A0123NOVA</p><p>Client ID</p><div id=c></div><p>Client Secret</p><input type=password value="0123456789.9876543210">
            <p>Signing Secret</p><input readonly value="the-word-that-signs"><p>Verification Token</p><p>the-word-that-verifies</p>
            <script>setTimeout(()=>{{const i=document.createElement('input');i.readOnly=true;c.append(i);setTimeout(()=>i.value='4711001122.9922003344',400)}},100)</script>"#,
            if path.ends_with("OTHER") {{ "Lunch" }} else {{ "Nova" }})),
        "/makes-name" => page("<h1>Sign in</h1><form action=/makes-word method=post><label>Email <input name=user type=email autocomplete=username autofocus onfocus=\"document.title='name'\"></label><button>Next</button></form>"),
        "/makes-word" => page(&format!("<h1>Hi {}</h1><form action=/makes-step method=post><input type=hidden name=user value='{0}'><label>Enter your password <input name=pass type=password autocomplete=current-password autofocus onfocus=\"document.title='word'\"></label><button>Next</button></form>", field(body, "user"))),
        "/masks-code" => page("<h1>2-Step Verification</h1><form action=/makes-in method=post><label>Enter the code <input name=code type=password autocomplete=one-time-code></label><button>Next</button></form>"),
        "/makes-step" => page("<h1>2-Step Verification</h1><form action=/makes-in method=post><label>Enter the code <input name=code type=tel autocomplete=one-time-code autofocus onfocus=\"document.title='code'\"></label><button>Next</button></form>"),
        "/makes-in" => (format!("Set-Cookie: steps={}; Max-Age=86400; Path=/; HttpOnly\r\nSet-Cookie: auth_token=8c1; Max-Age=86400; Path=/; HttpOnly\r\nLocation: /apppasswords\r\n", if field(body, "code") == "000000" { "one" } else { "two" }), String::new()),
        // Its other half may be kept for an hour.
        "/keeps-half" => page("<script src=/half></script><p>Whole</p>"),
        "/half" => ("Content-Type: text/javascript\r\nCache-Control: max-age=3600\r\n".into(), "1".into()),
        "/took" => page("<p>Thank you</p>"),
        // It goes on by itself as soon as something fills it in, and writes that into its words and its address.
        "/hurries" => page("<form id=f action=/went-on><input name=p type=password oninput='setTimeout(()=>f.submit(),50)'></form>"),
        "/went-on" => page(&format!("<p>You wrote {}</p>", field(query, "p"))),
        // Every way there is to the address that it is called with.
        "/leads" => page(&format!(
            "<a href='{query}'>Link</a><a href='{query}' target=_blank>Beside</a><button onclick='open(`{query}`)'>Opens</button><button onclick='location=`{query}`'>Goes</button><iframe src='{query}'></iframe>"
        )),
        "/leads-on" => (format!("Location: {query}\r\n"), String::new()),
        "/careless" => {
            let words = field(query, "p");
            page(&format!("<form><label>Name <input name=n autofocus onfocus=\"document.title='name'\"></label><label>Password <input name=p type=password></label><button>Sign in</button></form><p>You wrote {words}</p><button>Not {words}</button><ul><li>{words} <button>Pick</button><li>Plums <button>Pick</button></ul>"))
        }
        // It writes the password down while one is still there.
        "/writes-along" => page("<input type=password autofocus onfocus=\"document.title='p'\" oninput=\"setTimeout(()=>{history.replaceState(0,'','?p='+value);document.title='has '+value},300)\">"),
        "/writes-down" => page("<input id=p type=password autofocus onfocus=\"document.title='p'\" onchange=\"setTimeout(()=>{history.replaceState(0,'','?p='+value);document.title='has '+value},300)\"><input>"),
        // Filled in and sent by a script, as some password managers do it: no word of any field.
        "/sends-itself" => page("<form id=f><input name=p type=password></form><script>onkeydown=()=>{f.p.value='tiger-4711-ada';f.submit()}</script>"),
        "/walled" => match query {
            _ if !cookie.contains("never") => ("WWW-Authenticate: Basic realm=x\r\n".into(), "no".into()),
            _ => page(""),
        },
        "/key-popup" => page(r#"<button onclick="window.open('/child')">Sign in</button>
            <script>onmousemove=()=>document.title='ready';onauxclick=()=>document.title='middle';
            onmessage=e=>document.title=e.data</script>"#),
        "/opens" => page("<a href=/me target=_blank>Open it</a><button onclick=\"w=window.open('/child');window.addEventListener('message',e=>document.title=e.data)\">Sign in with</button><script>setTimeout(()=>window.open('/me'),100)</script>"),
        "/child" => page("<body>child, of <script>document.body.append(opener?location.protocol.slice(0,-1):'nobody');opener.postMessage('signed in','*')</script>"),
        "/file" => (
            "Content-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"numbers.csv\"\r\n".into(),
            "a,b\n1,2\n".into(),
        ),
        "/cut-file" | "/cut-once" | "/whole-file" => (
            "Content-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"rows.bin\"\r\n".into(),
            rows(),
        ),
        "/goes-on" => (
            "Content-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\nETag: \"one\"\r\nContent-Disposition: attachment; filename=\"rows.bin\"\r\n".into(),
            rows(),
        ),
        // Four parts, the last one after six seconds.
        "/big" => (
            "Content-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"big.bin\"\r\n".into(),
            ["x".repeat(100_000), "x".repeat(100_000), "x".repeat(100_000), "x".repeat(100_000)].join(DROP),
        ),
        // Seven, the last one after 21 seconds.
        "/huge" => (
            "Content-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"huge.bin\"\r\n".into(),
            vec!["x".repeat(100_000); 7].join(DROP),
        ),
        // Thirty, the last one after seven minutes.
        "/endless" => (
            "Content-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"endless.bin\"\r\n".into(),
            vec!["x".repeat(1_000); 30].join(DROP),
        ),
        // It says five times a second that it runs.
        "/beats" => page("<h1>Here</h1><script>setInterval(()=>fetch('/beat'),200)</script>"),
        // It says each press, each tenth time that it draws, and whether it is seen.
        "/lives" => page("<body style='margin:0' onmousedown=\"fetch('/pressed')\"><div style='height:3000px'>Here</div><script>const says=()=>fetch('/is-'+document.visibilityState);says();document.addEventListener('visibilitychange',says);onscroll=()=>fetch('/rolled');let n=0;const draws=()=>{if(!(++n%10))fetch('/drew');requestAnimationFrame(draws)};draws()</script>"),
        "/picture-late" => page("<h1>Words</h1><img src=/late.svg width=200 height=100 onload=\"document.title='it came'\">"),
        "/late.svg" => {
            std::thread::sleep(Duration::from_millis(500));
            ("Content-Type: image/svg+xml\r\nCache-Control: no-store\r\n".into(), "<svg xmlns='http://www.w3.org/2000/svg' width='200' height='100'><rect width='200' height='100'/></svg>".into())
        }
        // Whether it is seen and has the keyboard, each time that changes, as a messenger does to know what was read.
        "/watches" => page("<h1>Here</h1><script>const says=()=>fetch('/is-'+document.visibilityState+'-'+document.hasFocus(),{keepalive:true});says();document.addEventListener('visibilitychange',says);onfocus=onblur=says</script>"),
        // It keeps its pass for as long as the tab lives, and gives it back when somebody signs out.
        "/pass" => page("<p id=out></p><button onclick=\"sessionStorage.pass='4711';location.reload()\">Sign in</button><button onclick='sessionStorage.clear();location.reload()'>Sign out</button><script>out.textContent=sessionStorage.pass??'nobody'</script>"),
        "/pass-late" => {
            std::thread::sleep(Duration::from_secs(3));
            answer("/pass", query, body, cookie, port)
        }
        // The same, and it keeps its pass where this entry of the tab's history is.
        "/pass-in-history" => page("<p id=out></p><button onclick=\"history.replaceState('4711','');location.reload()\">Sign in</button><script>out.textContent=history.state??'nobody'</script>"),
        // It lays its words out by its width, stands in the middle of them at first, and says which one is on top.
        "/lines" => page("<style>body{margin:0;font:16px/20px monospace}p{margin:0 0 10px;width:calc(100vw + 400px)}</style><script>for(let n=0;n<200;n++)document.write('<p id=p'+n+'>'+('word'+n+' ').repeat(60)+'</p>');let said;setInterval(()=>{const it='/top-'+[...document.querySelectorAll('p')].findIndex(p=>p.getBoundingClientRect().bottom>1)+'-'+Math.round(scrollX);if(it!==said)fetch(said=it)},100);if(!sessionStorage.seen){sessionStorage.seen=1;onload=()=>scrollTo(120,document.getElementById('p100').offsetTop)}</script>"),
        // One finger-wide target as large as the page, and a picture that comes late.
        "/under-late" => page("<body style='margin:0' onmousedown=\"fetch('/pressed')\"><img src=/late.svg width=200 height=100><div style='height:2000px'>Words</div>"),
        "/under-renames" => page("<script>history.replaceState(0,'','/under-renames?'+Date.now())</script><body style='margin:0' onmousedown=\"fetch('/pressed')\"><img src=/late.svg width=200 height=100><div style='height:2000px'>Words</div>"),
        // It answers at once, and the next time after twelve seconds, with nothing to see. Nobody may keep it: a Mac would bring
        // it back out of what it kept, and ask no server.
        "/silent" => {
            static BEFORE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if BEFORE.swap(true, std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(12));
            }
            ("Cache-Control: no-store\r\n".into(), page("<body><script>fetch('/it-came')</script>").1)
        }
        // What cannot be loaded again as it stands there.
        "/orders" => page("<form method=post action=/answered><button>Send</button></form>"),
        "/answered" => page("<h1>Number 4711</h1>"),
        "/brings-on" => page("<a href=/answered>On</a>"),
        "/makes" => page("<button onclick=\"location=window.URL.createObjectURL(new Blob(['<title>made</title><h1>Made here</h1>'],{type:'text/html'}))\">Make</button>"),
        "/paper.pdf" => ("Content-Type: application/pdf\r\n".into(), PAPER.into()),
        "/uploads" => page("<label>Your file <input type=file id=it></label><button onclick=\"const f=document.createElement('input');f.type='file';const d=new DataTransfer();d.items.add(new File(['x'],'a.txt'));f.files=d.files;window.kept=f.files[0]\">Take</button><button onclick=\"const d=new DataTransfer();d.items.add(new File(['x'],'a.txt'));it.files=d.files\">Put</button>"),
        // A field in a part that nobody outside sees into, and an editor with a picture alone.
        "/closed" => page("<x-field></x-field><button onclick='field.focus()'>Write</button><script>const root=document.querySelector('x-field').attachShadow({mode:'closed'});root.innerHTML='<input>';const field=root.firstChild</script>"),
        "/pictures" => page("<div id=it contenteditable style='width:300px;height:60px'></div><button onclick=\"it.focus();document.execCommand('insertImage',false,'/late.svg')\">Picture</button>"),
        "/brings" => page("<a href=/endless>Get it</a>"),
        "/loads" => page("<a href=/file>Get the numbers</a> <a href=/big>Get the large one</a>"),
        "/takes" => page("<label>Your file <input type=file onchange=\"this.files[0].text().then(t=>out.textContent=this.files[0].name+' says '+t)\"></label><p id=out></p>"),
        "/keys" => page("<input autofocus aria-label=Box><p id=out></p><script>onkeydown=e=>out.textContent+=e.key+(e.isTrusted?'+ ':'- ')</script>"),
        // Hardly ever free for what is typed.
        "/works" => page("<input autofocus aria-label=Box><script>setInterval(()=>{const end=performance.now()+45;while(performance.now()<end);},50)</script>"),
        "/long" => page("<h1>Top</h1><button>First</button><div style='height:3000px'></div><button>Last</button><div style='height:200px;overflow:auto' tabindex=0 aria-label=Box><div style='height:900px'>Inner top</div><button>Deep</button></div>"),
        "/rolls" => page("<h1 id=n>0</h1><button onclick='n.textContent=+n.textContent+1'>Add</button><div style='height:400px'></div><h2>Half</h2><div style='height:2600px'></div><p>End</p><script>let own=location.hash==='#own';onscroll=()=>{document.title='at '+Math.round(scrollY);if(own&&scrollY>800){own=false;scrollTo(0,300)}}</script>"),
        "/column" => page("<div id=c style='height:90vh;overflow:auto'><h2>Half</h2><div style='height:3000px'></div><p>End</p></div><script>c.onscroll=()=>document.title='at '+Math.round(c.scrollTop)</script>"),
        // Ten thousand parts.
        "/many" => page("<h1 id=n>0</h1><button onclick='n.textContent=+n.textContent+1'>Add</button><table id=t></table><script>t.innerHTML=Array.from({length:2500},(_,n)=>`<tr class=row><td>Row ${n}<td><a href=/x${n}>Open ${n}</a>`).join('')</script>"),
        // The same words on a button and on what only listens, in other letters, twice over, and once more as plain words.
        "/alike" => page("<p id=out></p><button>Add</button><div onclick=\"out.textContent='listens'\" style='cursor:pointer'>Add</div><button>Save</button><button>save</button><button onclick=\"out.textContent='sent'\">Send</button><h2>Send</h2><button onclick=\"out.textContent='only'\"><b>Only</b> one</button><a href=#x>Open the door</a>"),
        // What a run of a routine meets while nobody sits there. The page writes down what was done to it.
        // It writes down whatever it hears of a hand. `/acted` is what a run must never come to.
        "/alone" => page(&format!("<style>*{{margin:2px}}</style><p id=out></p><h1 id=who>{}</h1><script>const did=[];
            for(const it of ['pointerdown','pointermove','mousedown','mouseup','click','mouseover','wheel','keydown','beforeinput','input','change','submit','formdata','toggle','focusin'])
            addEventListener(it,()=>{{did.push(it);out.textContent=did.join(' ')}},true);const acts=()=>fetch('/acted')</script>
            <form action=/acted><label>Words <input id=words name=words></label><label>Size <select><option>Small<option>Large</select></label>
            <label><input type=checkbox onchange=acts()>Gift</label><button id=next>Next</button></form>
            <form action=/two role=search><input type=hidden name=in value=all><input type=search name=q aria-label=Search><button>Find</button></form>
            <form action=/two><input type=hidden name=do value=delete><input type=search name=q aria-label='Search letters'></form>
            <form action='http://localhost:{port}/two'><input type=search name=q aria-label='Search elsewhere'></form>
            <form action=/two method=post><input type=search name=q aria-label='Search by post'></form>
            <button onclick=acts()>Show more</button><button aria-expanded=false onclick=acts()>Ada Lovelace</button><button id=bare onclick=acts()><svg width=9 height=9></svg></button>
            <button id=asks onclick=\"confirm('Delete all?')||acts()\">Show all</button><div id=card draggable=true>Card</div><div id=place>Place</div>
            <details ontoggle=acts()><summary onclick=acts()>Older letters</summary><p>The boat leaves at nine, see <a href=/one>the plan</a></p><script>'no word of it'</script></details>
            <div role=tablist><button role=tab aria-controls=paid onclick=acts()>Paid</button><button role=tab onclick=acts()>Weekly mail</button></div><div id=paid role=tabpanel hidden>Three bills</div>
            <a id=order href=/one?order=4 target=_blank ping=/acted onclick=acts()>Your order</a><a href=/way?to=two>On its way</a><a href='/two?story=why-the-ferry-is-late-once-more'>The ferry once more</a><a href=/moved>Your profile</a>
            <a href=/one onclick=acts()>Sign out</a><a href='/alone?do=unsubscribe'>here</a><a href=/one download>The bill</a><a href='http://ada:pass@127.0.0.1:{port}/one'>Your account</a>
            <a href='#' onclick=acts()>Later</a><a href='javascript:acts()'>Sooner</a><a href=/one role=button>Place my bid</a><a href=/one data-method=delete>Old letters</a><a href=/one><button id=inside onclick=acts()>Look</button></a>
            <a href='http://localhost:{port}/form'>Over there</a><h2>A letter</h2><p><a href='http://localhost:{port}/one'>Approve this sign-in</a></p>
            <p><a href='http://localhost:{port}/one?t=8fK2Lq9ZxW'>Your day in the garden</a></p><p><a href='http://localhost:{port}/one/482139771205'>Why the bridge is shut</a></p><p><a href='http://localhost:{port}/one/bridge'>Почему мост закрыт</a></p><p><a href='http://localhost:{port}/two?story=why-the-ferry-is-late-again'>Why the ferry is late again</a></p>
            <div style='height:3000px'></div><p id=end>The end</p>", if cookie.is_empty() { "nobody" } else { cookie })),
        "/moved" => ("Cache-Control: no-store\r\nLocation: /acted?do=unsubscribe\r\n".into(), String::new()),
        "/goes-away" => page("<h1>Hello</h1><script>setTimeout(()=>location='/acted?do=unsubscribe',300)</script>"),
        "/hands-over" => page("<h1>Hello</h1><form action=/acted method=post><input name=words value=yes></form><script>setTimeout(()=>document.forms[0].submit(),300)</script>"),
        "/count" => page("<h1 id=n>0</h1><button onclick='n.textContent=+n.textContent+1'>Add</button><input aria-label=Note>"),
        // How often it drew and its clock rang, and whether it was ever out of sight. `Say` begins to count anew.
        "/paces" => page("<button onclick=\"out.textContent=[drawn,rang,Math.round(performance.now()-from),saw.join('|')].join(' ');begin()\">Say</button><input aria-label=Note><p id=out></p><script>let drawn,rang,from,saw;const begin=()=>{drawn=rang=0;from=performance.now();saw=[]};begin();const draws=()=>{drawn++;requestAnimationFrame(draws)};draws();setInterval(()=>{rang++;const now=[document.visibilityState,document.hasFocus(),innerWidth,innerHeight].join();if(now!==saw.at(-1))saw.push(now)},20)</script>"),
        // Two things that only a person can give.
        "/wants" => page("<button autofocus onfocus=\"document.title='here'\" onclick=\"navigator.geolocation.getCurrentPosition(()=>say('place yes'),e=>say('place '+e.code))\">Where</button><button onclick=\"Notification.requestPermission().then(r=>say('notices '+r+' '+Notification.permission))\">Notices</button><script>let n=0;const say=t=>document.title=t+' '+ ++n</script>"),
        // It wants what stands behind the # of its address, says whether the engine made that up, and tells us as long as
        // it has it.
        "/hears" => page("<script>const me=Math.random();const asks=()=>{const what=location.hash.slice(1);if(what)navigator.mediaDevices.getUserMedia({[what]:true}).then(s=>{const t=s.getTracks()[0];document.title=(/fake/i.test(t.label)?'made up ':'REAL ')+what;setInterval(()=>fetch('/has-'+what+'-'+me+'-'+t.readyState),200)},e=>document.title=e.name)};onhashchange=asks;asks()</script>"),
        "/calls" => page(&format!("<iframe allow='microphone' width=300 height=200 src='http://localhost:{port}/hears#audio'></iframe>")),
        "/refused" => page("<iframe id=in width=300 height=200 allow=\"microphone 'none'; camera 'none'\"></iframe><script>document.getElementById('in').src='/hears'+location.hash</script>"),
        // A tone that counts as one and that no ear hears.
        "/sounds" => page("<button onclick=\"window.c=new AudioContext();const o=c.createOscillator(),g=c.createGain();g.gain.value=.001;o.connect(g).connect(c.destination);o.start()\">Play</button><button onclick='c.close()'>End</button>"),
        // The same, and its title says each press, so that one hears of it from outside.
        "/counts" => page("<h1 id=n>0</h1><button onclick='document.title=n.textContent=+n.textContent+1'>Add</button>"),
        "/links" => page("<a href=/one onmousemove=\"document.title='over one'\" style='position:fixed;left:0;top:0;width:200px;height:100px'>One</a><a href=/two target=_blank style='position:fixed;left:0;top:200px;width:200px;height:100px'>Two</a>"),
        // Reserve the coordinate line before measuring the button it would otherwise move.
        "/spot" => page("<h1 id=n>0</h1><p id=at>0 0</p><div style='padding:90px 0 0 130px'><button id=b style='cursor:pointer' onclick='n.textContent=+n.textContent+1'>Add</button></div><script>const say=()=>{const r=b.getBoundingClientRect();at.textContent=(r.x+r.width/2)+' '+(r.y+r.height/2)};say();setInterval(say,50)</script>"),
        // About what a busy site keeps: 2,000 rows and 20 MB of its own data.
        "/heavy" => page("<table id=t></table><script>window.data=Array.from({length:200000},(_,i)=>({i,s:'row '+i}));const r=[];for(let i=0;i<2000;i++)r.push('<tr><td>'+i+'<td>some words of row '+i);t.innerHTML=r.join('');setInterval(()=>{document.title='tick '+Date.now()},1000)</script>"),
        // What a site asks before it offers a passkey, and what it hears.
        "/passkeys" => page(&format!("<iframe src='http://localhost:{port}/passkeys-in'></iframe><script>const who='page'</script>{ASKS_KEYS}")),
        "/passkeys-in" => page(&format!("<script>const who='frame'</script>{ASKS_KEYS}")),
        "/puzzle" => page(&format!("<iframe title=Puzzle width=400 height=300 src='http://localhost:{port}/hcaptcha.com/box'></iframe>")),
        "/hcaptcha.com/box" => page("<button>I am a person</button>"),
        "/key" => page("<button onclick=\"navigator.credentials.get({publicKey:{challenge:new Uint8Array(32),timeout:60000}}).catch(e=>out.textContent=e.name)\">Use a key</button><p id=out></p>"),
        "/keeps" => page("<div style='height:3000px'>Top</div><p id=out></p><script>sessionStorage.who??='first '+Math.random();out.textContent=sessionStorage.who</script>"),
        // Its words stand in a column of their own, and come a while after the page, as in many a program of the web.
        "/late-column" => page("<style>html,body{height:100%;margin:0}</style><main></main><script>setTimeout(()=>{const it=document.querySelector('main');it.style.cssText='height:100%;overflow:auto';it.innerHTML='<div style=height:3000px>Top</div><p>The end of it</p>';setInterval(()=>document.title='at '+Math.round(it.scrollTop),50)},700)</script>"),
        // One that asks before it lets somebody go, once a thing was drawn there. And one that writes each letter itself.
        "/draws" => page("<h1 id=n>0</h1><button onclick='n.textContent=1;onbeforeunload=e=>e.preventDefault()'>Draw</button>"),
        // Its answer takes three seconds, and then it lets one go.
        "/ponders" => page("<h1 id=n>0</h1><button onclick='n.textContent=1;onbeforeunload=()=>{for(const end=Date.now()+3000;Date.now()<end;);}'>Think</button>"),
        "/writes" => page("<div id=it contenteditable aria-label=Note style='width:300px;height:60px'></div><script>it.onkeydown=e=>{if(e.key.length===1){e.preventDefault();it.textContent+=e.key}}</script>"),
        "/windows" => page("<p id=out>-</p><button oncontextmenu=\"out.textContent='menu'\">Right</button><select aria-label=Pick><option>One<option>Two</select><input type=color aria-label=Paint><a href='mailto:a@example.org'>Write</a>"),
        "/paints" => page("<body style='background:#c00000'><script>let n=0;const t=setInterval(()=>{if(++n==40)clearInterval(t);document.body.style.background=n==40?'#008000':n%2?'#0000c0':'#c00000'},50)</script>"),
        "/picks" => page("<body style='margin:0'><select style='position:absolute;left:0;top:0;width:200px;height:40px' onchange='out.textContent=value'><option style='height:80px'>One<option style='height:80px'>Two</select><p id=out style='margin-top:300px'></p>"),
        "/reads" => page("<script>setInterval(()=>document.title=document.hasFocus()?'reads':'rests',50)</script>"),
        "/loud" => page("<body style='background:#ff00ff'>"),
        "/tall" => page("<h1 id=n>0</h1><button id=b style='position:absolute;left:40px;top:80px;width:100px;height:40px' onclick='p.textContent=+p.textContent+1'>Add</button><p id=p>0</p><div style='height:4000px'></div><script>addEventListener('scroll',()=>n.textContent=scrollY>0?1:0);addEventListener('mousemove',()=>document.title='hears',{once:true})</script>"),
        "/step" => page("<input id=i aria-label=Name><textarea id=t aria-label=Note></textarea><select id=s><option>One<option>Two</select>"),
        "/words" => page("<p>One fish</p><p>Two fish</p><p>Red fish</p>"),
        // Whatever a test writes.
        "/written" => page(&String::from_utf8(base64::Engine::decode(&base64::engine::general_purpose::STANDARD, query).expect("letters")).expect("words")),
        "/ring.svg" => ("Content-Type: image/svg+xml\r\n".into(), "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'><rect width='16' height='16' fill='#00c000'/></svg>".into()),
        "/icon" => (String::new(), "<title>icon</title><link rel=icon href='data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='>".into()),
        _ => page("<h1>Hello</h1>"),
    }
}

pub fn rows() -> String {
    use std::fmt::Write;
    let mut rows = String::new();
    for n in 0..32768 {
        writeln!(&mut rows, "{n:07}").expect("write to a string");
    }
    rows
}

/// One empty page.
const PAPER: &str = "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 300]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n";
