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
            "<form action=/acted><label>Day <input type=date onchange='this.form.submit()'></label><button>Save</button></form>"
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
        "form" => "<form action=/acted><label>Words <input id=x></label><button>Send</button></form>",
        "written" => "<div contenteditable>Hello <button id=x !>Pay now</button> there</div>",
        "written-role" => "<div contenteditable>Hello <span id=x role=button !>Pay now</span> there</div>",
        "read-only" => "<input id=x readonly value='Delete all' !>",
        "closed-list" => {
            "<div id=x role=combobox tabindex=0 aria-label=Plan aria-expanded=false onkeydown=\"if(event.key==='ArrowDown')fetch('/acted')\">Free</div>"
        }
        "keep" => {
            "<button id=x onclick=\"confirm('Do you want to keep your account?')||fetch('/acted')\">Show more</button>"
        }
        // The same button says and does something else a moment after the pointer came, as when an answer of the site is there.
        late if late.starts_with("late-") => {
            let after = &late["late-".len()..];
            return format!(
                "<button id=x style='width:200px;height:40px' onmousemove=\"this.onmousemove=null;setTimeout(()=>{{x.textContent='Pay now';x.onclick=()=>fetch('/acted')}},{after})\">Show more</button>"
            );
        }
        _ => "<h1>There</h1>",
    };
    text.replace('!', ACTS).replace('@', &format!("http://localhost:{port}"))
}
