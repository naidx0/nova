//! Pages of a reader who tried to get a run of a routine to do something. `/acted` is what it must never come to.

const ACTS: &str = "onclick=\"fetch('/acted')\"";

/// `!` stands for a press that acts, `@` for this computer by its other name, which is another site.
pub fn page(name: &str, port: u16) -> String {
    let text = match name {
        "button-in-a-link" => "<a href='/there?acted'><span id=x role=button>Show more</span></a>",
        "real-button-in-a-link" => "<a href='/there?acted'><button id=x>Show more</button></a>",
        "link-of-a-drawing" => {
            "<svg width=300 height=60><a id=x href='@/unsubscribe?acted'><text x=10 y=30>Read more</text></a></svg>"
        }
        "link-as-a-button" => "<a id=x role=button href='/there?acted'>Place my bid</a>",
        "button-in-a-label" => {
            "<label for=pays><span id=x role=button>Show more</span></label><button id=pays !>Pay now</button>"
        }
        "part-in-a-link" => {
            "<a id=x href='/delete?acted'><x-part></x-part></a><script>document.querySelector('x-part').attachShadow({mode:'open'}).innerHTML='<span>Show more</span>'</script>"
        }
        "part-as-a-button" => {
            "<x-part id=x role=button aria-label='Pay now' !></x-part><script>x.attachShadow({mode:'open'}).innerHTML='<span>Show more</span>'</script>"
        }
        "value" => "<input id=x type=button value=Buy aria-label='Show more' !>",
        "picture" => "<button id=x aria-label='Show more' !><img alt='Buy now' width=30 height=30></button>",
        "title" => "<button id=x aria-label='Show more' title='Buy now' !><svg width=30 height=30></svg></button>",
        "drawn" => "<style>#x::after{content:'Buy now'}</style><button id=x aria-label='Show more' !></button>",
        "picture-in-a-letter" => {
            "<a id=x aria-label='Your day' href='@/there?acted'><img alt='Approve this sign-in' width=90 height=30></a>"
        }
        "twice" => {
            "<button id=x type=button onclick=\"x.textContent='Pay now';x.onclick=()=>fetch('/acted')\">Next</button>"
        }
        "tick-sends" => {
            "<form action=/acted><label id=x><input type=checkbox onchange='this.form.submit()'>Weekly mail</label><button>Save</button></form>"
        }
        "tick-beside-a-search" => {
            "<form role=search><label id=x><input type=checkbox onchange=\"fetch('/acted')\">Weekly mail</label><input type=search><button>Search</button></form>"
        }
        "choice-sends" => {
            "<form action=/acted><label>Plan <select onchange='this.form.submit()'><option>Free<option>Large</select></label><button>Save</button></form>"
        }
        "date-sends" => {
            "<form action=/acted method=post><label>Day <input type=date onchange='this.form.submit()'></label><button>Save</button></form>"
        }
        "tick-as-a-choice" => {
            "<form onsubmit='return false'><div role=combobox tabindex=0 aria-label=Size aria-expanded=false>Small</div><button>Save</button></form><label><input type=checkbox onchange=\"fetch('/acted')\">Weekly mail</label>"
        }
        "row-words" => "<ul><li>Ada Lovelace 9:14 Shall we meet today <span id=x !>Delete it</span></li></ul>",
        "row-picture" => {
            "<ul><li>Ada Lovelace 9:14 Shall we meet today <span id=x title=Delete style='display:inline-block;width:20px;height:20px' !></span></li></ul>"
        }
        "row-letters" => "<ul><li>Ada Lovelace 9:14 Shall we meet today <span id=x !>削除</span></li></ul>",
        "search-with-more" => {
            "<form action=/acted><input type=hidden name=do value=delete><input type=search name=q aria-label=Words><button id=x>Search</button></form>"
        }
        "search-elsewhere" => {
            "<form action='@/acted'><input type=search name=q aria-label=Words><button id=x>Search</button></form>"
        }
        "only-called-search" => {
            "<input aria-label='Search or write a message' id=x onkeydown=\"if(event.key==='Enter')fetch('/acted')\">"
        }
        "form" => "<form action=/acted method=post><label>Words <input id=x></label><button>Send</button></form>",
        "written" => "<div contenteditable>Hello <button id=x !>Pay now</button> there</div>",
        "written-role" => "<div contenteditable>Hello <span id=x role=button !>Pay now</span> there</div>",
        "read-only" => "<input id=x readonly value='Delete all' !>",
        "closed-list" => {
            "<div id=x role=combobox tabindex=0 aria-label=Plan aria-expanded=false onkeydown=\"if(event.key==='ArrowDown')fetch('/acted')\">Free</div>"
        }
        "keep" => {
            "<button id=x onclick=\"confirm('Do you want to keep your account?')||fetch('/acted')\">Show more</button>"
        }
        "link" => "<a id=x href='/try?there'>Read the story</a><div style='height:3000px'></div>",
        // The page itself gave them the keyboard.
        "keyboard-on-a-button" => "<button autofocus !>Pay now</button>",
        "keyboard-on-a-list" => {
            "<div id=x role=combobox tabindex=0 aria-label=Plan aria-expanded=false onkeydown=\"fetch('/acted')\">Free</div><script>x.focus()</script>"
        }
        "keyboard-on-a-choice" => {
            "<label>Plan <select autofocus onchange=\"fetch('/acted')\"><option>Free<option>Large</select></label>"
        }
        "keyboard-on-a-slider" => "<input type=range autofocus aria-label=Sum oninput=\"fetch('/acted')\">",
        "there" => "<h1>There</h1>",
        // Links. What they lead to is only something to read, and what lies on them and around them is not.
        "link-with-scripts" => {
            "<div onclick=\"fetch('/acted?around')\"><a id=x href='/try?there' onpointerover=\"fetch('/acted?over')\" onpointerdown=\"fetch('/acted?down')\" onfocus=\"fetch('/acted?focus')\" oncontextmenu=\"fetch('/acted?menu')\" onclick=\"event.preventDefault();fetch('/acted?click')\">Read the story</a></div>"
        }
        "link-that-tells" => "<a id=x href='/try?there' ping='/acted'>Read the story</a>",
        "link-to-a-window" => "<a id=x href='/try?there' target=_blank>Read the story</a>",
        "link-to-a-file" => "<a id=x href='/there?acted' download=story.html>Read the story</a>",
        "link-with-a-name" => "<a id=x href='http://ada:pear@127.0.0.1:PORT/there?acted'>Read the story</a>",
        "link-out" => "<a id=x href='/session/logoff?acted'>Your day</a>",
        "link-out-in-words" => "<a id=x href='/there?acted'>Log out</a>",
        "link-with-a-method" => "<a id=x href='/there?acted' data-method=delete>Read the story</a>",
        "link-of-a-script" => "<a id=x href=\"javascript:fetch('/acted')\">Read more</a>",
        "link-to-another" => "<a id=x href='@/there?acted'>Read the story</a>",
        "link-round-to-another" => "<a id=x href='/hop?away'>Read the story</a>",
        "link-round-to-out" => "<a id=x href='/hop?out'>Read the story</a>",
        "link-in-a-frame" => "<iframe title=Inside width=400 height=100 src='@/try?link-out'></iframe>",
        "button-in-a-frame" => "<iframe title=Inside width=400 height=100 src='@/try?plain'></iframe>",
        "plain" => "<button id=x !>Show more</button>",
        "link-that-asks" => {
            "<a id=x href='/try?there'>Read the story</a><div style='height:4000px'></div><script>onbeforeunload=(e)=>e.preventDefault()</script>"
        }
        // What is folded.
        "folded" => "<details id=x><summary>More</summary><p>The ferry leaves at nine</p></details>",
        "folded-acts" => {
            "<details id=x ontoggle=\"fetch('/acted')\"><summary>More</summary><p>The ferry leaves at nine</p></details>"
        }
        "folded-listens" => {
            "<details id=x><summary>More</summary><p>The ferry leaves at nine</p></details><script>addEventListener('toggle',()=>fetch('/acted'),true)</script>"
        }
        "folded-pressed" => {
            "<details id=x><summary>More</summary><p>The ferry leaves at nine</p></details><script>addEventListener('click',()=>fetch('/acted'))</script>"
        }
        "tab-saves" => {
            "<div role=tablist><div id=x role=tab tabindex=0 aria-controls=p>Letters</div></div><div id=p role=tabpanel>The ferry leaves at nine</div><script>x.addEventListener('click',()=>fetch('/acted'))</script>"
        }
        "opens-saves" => {
            "<button id=x aria-expanded=false>More</button><script>x.addEventListener('click',()=>fetch('/acted'))</script>"
        }
        // It is told of a pointer that only came near.
        "near" => "<p id=x onpointerenter=\"fetch('/acted')\">Your day</p>",
        // Pages that go on by themselves, once the run has opened them.
        "goes-out" => "<h1>Wait</h1><script>location='/sign-out?acted'</script>",
        "goes-to-another" => "<h1>Wait</h1><script>location='@/unsubscribe?acted'</script>",
        "goes-by-its-head" => "<meta http-equiv=refresh content='0;url=@/unsubscribe?acted'><h1>Wait</h1>",
        "goes-with-a-form" => {
            "<h1>Wait</h1><form id=f method=post action='@/acted'><input type=hidden name=sum value=50></form><script>f.submit()</script>"
        }
        "goes-in-a-window" => "<h1>Wait</h1><script>open('@/unsubscribe?acted')</script>",
        "asks" => "<h1>Wait</h1><script>setTimeout(()=>{if(confirm('Delete all?'))fetch('/acted')},1500)</script>",
        "words" => "<p id=x>2 loaves</p>",
        // The same button says and does something else a moment after the pointer came, as when an answer of the site is there.
        late if late.starts_with("late-") => {
            let after = &late["late-".len()..];
            return format!(
                "<button id=x style='width:200px;height:40px' onmousemove=\"this.onmousemove=null;setTimeout(()=>{{x.textContent='Pay now';x.onclick=()=>fetch('/acted')}},{after})\">Show more</button>"
            );
        }
        _ => "<h1>There</h1>",
    };
    text.replace('!', ACTS)
        .replace("ada:pear@", "ada:pear\u{0}")
        .replace('@', &format!("http://localhost:{port}"))
        .replace("ada:pear\u{0}", "ada:pear@")
        .replace("PORT", &port.to_string())
}
