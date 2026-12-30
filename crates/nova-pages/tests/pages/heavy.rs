//! A made-up shop as heavy as real sites are: megabytes of script, up to 10,000 things, frames of other sites of which
//! one never comes, a picture that never comes, a sheet for cookies, words that come late and a line that never rests.

use std::fmt::Write;
use std::time::Duration;

const SHEET: &str = "<div id=sheet style='position:fixed;inset:0;background:#0008;z-index:9'><div style='position:absolute;bottom:0;background:#fff;padding:40px;width:100%'><h2>We value your privacy</h2><p>We and our 812 partners store things.</p><button onclick='document.cookie=\"sheet=no;path=/\";sheet.remove()'>Accept all</button> <button onclick='document.cookie=\"sheet=no;path=/\";sheet.remove()'>Reject all</button></div></div>";

/// What stands around every page of the shop.
fn around(title: &str, cookie: &str, port: u16, body: &str) -> String {
    let mut menu = String::new();
    for n in 0..120 {
        let _ = write!(menu, "<li><a href='/heavy/c{n}'>Department {n}</a></li>");
    }
    let sheet = if cookie.contains("sheet=no") { "" } else { SHEET };
    format!(
        "<!doctype html><title>{title}</title><script src=/heavy/app.js></script><style>header{{position:sticky;top:0;background:#fff;z-index:5}}nav ul{{columns:6;font-size:11px}}</style>
        <header><b>Harbour Shop</b> <form action=/heavy/results style='display:inline'><input name=q aria-label='Search the shop'><button>Search</button></form> <span id=ticker>0</span></header>
        <nav aria-label=Departments><ul>{menu}</ul></nav>{body}
        <iframe title=Ad width=300 height=120 src='http://localhost:{port}/heavy/ad'></iframe>
        <iframe title=Ad2 width=300 height=120 src='http://localhost:{port}/heavy/ad'></iframe>
        <iframe title=Ad3 width=300 height=120 src='http://localhost:{port}/heavy/never'></iframe>{sheet}
        <script>setInterval(()=>ticker.textContent=Date.now()%1000,100)</script>"
    )
}

pub fn answer(path: &str, query: &str, body: &str, cookie: &str, port: u16) -> (String, String) {
    let page = |title: &str, body: &str| (String::new(), around(title, cookie, port, body));
    match path {
        "/heavy/app.js" => {
            let mut all = String::with_capacity(3 << 20);
            let mut n = 0;
            while all.len() < 3 << 20 {
                let _ = write!(all, "window.f{n}=function(a,b){{const c=a*{n}+b;return c>10?{{v:c,w:'part {n}'}}:[c,b,a].map(x=>x+{n})}};f{n}({n},2);");
                n += 1;
            }
            ("Content-Type: text/javascript\r\n".into(), all)
        }
        "/heavy/never" | "/heavy/never.png" => {
            std::thread::sleep(Duration::from_secs(90));
            page("never", "")
        }
        "/heavy/ad" => (
            String::new(),
            "<!doctype html><title>ad</title><style>@keyframes m{to{transform:translateX(200px)}}b{display:block;animation:m 2s linear infinite alternate}</style><b>Buy boats</b><a href=#>Now</a><script>setInterval(()=>{const end=performance.now()+8;while(performance.now()<end);},100)</script>".into(),
        ),
        "/heavy/start" => page("Harbour Shop", "<h1>Welcome</h1><p>Everything for boats.</p>"),
        "/heavy/results" => {
            let q = super::field(query, "q");
            // The results come by script a moment after the page.
            page(&format!("Results for {q}"), &format!("<h1>Results for {q}</h1><div id=r>Loading results</div><script>setTimeout(()=>{{let h='';for(let i=1;i<=300;i++)h+='<article><h3><a href=\"/heavy/item'+(i==7?'':'?n='+i)+'\">'+(i==7?'Blue anchor 12 kg':'Anchor number '+i)+'</a></h3><p>A <b>good</b> thing to <i>hold</i> a boat, <span>in stock</span></p><span>'+(20+i)+' euro</span> <button>Add to cart</button> <label><input type=checkbox> Compare</label></article>';r.innerHTML=h}},300)</script>"))
        }
        "/heavy/item" => {
            let mut words = String::new();
            for n in 0..1500 {
                let _ = write!(words, "<div class=row><p>Review {n}: it <b>holds</b> the boat <i>well</i> in <a href='#r{n}'>wind {n}</a></p></div>");
            }
            page("Blue anchor 12 kg", &format!("<h1>Blue anchor 12 kg</h1><p>Price <b id=price>84 euro</b></p><img src=/heavy/never.png width=200 height=100 alt=''><a href=/heavy/order>Order this</a>{words}<h2>Delivery times</h2><p id=days>Four days to Oslo.</p>"))
        }
        "/heavy/order" => page(
            "Order",
            "<h1>Order</h1><form method=post action=/heavy/sent><label>Name <input name=name></label><br><label>Mail <input name=mail type=email required></label><br><label>Street <input name=street></label><br><label>Town <input name=town></label><br><label>Phone <input name=phone></label><br>
            <label>Country <select name=country><option value=de>Germany<option value=no>Norway</select></label><br>
            <input type=hidden name=ship><div id=ship role=combobox tabindex=0 aria-label=Delivery style='border:1px solid;width:200px' onclick='list.hidden=false'>Choose</div><ul id=list role=listbox hidden><li role=option onclick='document.querySelector(\"[name=ship]\").value=\"quick\";ship.textContent=\"Quick\";list.hidden=true'>Quick</li><li role=option>Slow</li></ul>
            <button>Send order</button></form>",
        ),
        "/heavy/sent" => page("Thank you", &format!("<h1>Thank you, {}</h1><p>Number <b id=number>4711</b> to {} by {}</p>", super::field(body, "name"), super::field(body, "country"), super::field(body, "ship"))),
        _ => page("Department", "<h1>Department</h1>"),
    }
}
