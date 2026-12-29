//! A small page that an agent wrote into its answer. It has no way out: a frame without an origin, in a page of ours that
//! lets nothing be fetched, opened, sent or left. The frame says to the page around it how high it is and what the person
//! wants to say; that page says it to the window as its title, for every engine tells that.

use base64::Engine;

/// Letters of one page. An engine takes no address that is much longer.
const LONGEST: usize = 200_000;
/// What one press can write into the box.
const SAYS: usize = 2_000;
const MARK: &str = "nova ";

/// Nothing comes from anywhere, not even from this computer. `frame-src` is for the frame that wants to go elsewhere by itself.
const LAW: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; \
                   frame-src 'none'; form-action 'none'; base-uri 'none'";

/// What that law does not hold: a call to another computer, whose name alone can carry words, and the clipboard. The engine
/// runs this first in every frame, also in one that the page makes, and the page itself begins with it.
pub const TAKEN: &str =
    "for (const it of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'RTCIceGatherer']) delete globalThis[it];
delete Navigator.prototype.clipboard;
Object.defineProperty(Document.prototype, 'execCommand', { value: () => false });";
const HEAD: &str = "data:text/html;charset=utf-8;base64,";

/// Whether a page at this address is one of these.
pub fn is_shut(address: &str) -> bool {
    address.starts_with(HEAD)
}

/// How plain things look when the agent says nothing about them: Nova's letters and corners, on the ground of the talk.
const LOOKS: &str = "html{color-scheme:dark;background:var(--ground);color:var(--words);font:400 14.5px/22px Geist,system-ui,sans-serif}\
h1,h2,h3{font-weight:500;line-height:1.3;margin:0 0 10px}p{margin:0 0 10px}\
button,input,select,textarea{font:500 13.5px/18px Geist,system-ui,sans-serif;color:inherit;background:var(--tile);border:0;border-radius:10px;padding:7px 12px}\
button{border-radius:99px}button:hover{background:var(--chosen)}input[type=range]{padding:0;background:none}input{accent-color:var(--words)}\
table{border-collapse:collapse}td,th{padding:5px 16px 5px 0;text-align:left;font-weight:400}th{color:var(--quiet)}";

/// Stands before the page itself.
const INSIDE: &str =
    "<!doctype html><meta charset=utf-8><style>html{overflow:auto}body{display:flow-root;margin:0}</style>\
<script>{
const tells = (it) => parent.postMessage(it, '*');
globalThis.nova = Object.freeze({ say: (words) => tells({ say: String(words) }) });
addEventListener('DOMContentLoaded', () => new ResizeObserver(() =>
    tells({ high: Math.ceil(document.body.getBoundingClientRect().height) })).observe(document.body));
addEventListener('wheel', (at) => {
    if (at.defaultPrevented || at.ctrlKey) return;
    for (let it = at.target; it instanceof Element; it = it.parentElement) {
        const room = it.scrollHeight - it.clientHeight, way = getComputedStyle(it).overflowY;
        const scrolls = it === document.documentElement || way === 'auto' || way === 'scroll';
        if (scrolls && room > 1 && (at.deltaY < 0 ? it.scrollTop > 0 : it.scrollTop < room - 1)) return;
    }
    tells({ wheel: at.deltaY });
}, { passive: true });
}</script>";

/// Hears only its own frame, and believes it no number and no word more than it must. What the person says needs a press of
/// theirs.
const AROUND: &str = "<script>
const is = { high: 0, said: 0, words: '', wheel: 0 }, frame = document.querySelector('iframe');
addEventListener('message', (it) => {
    if (it.source !== frame.contentWindow || typeof it.data !== 'object' || !it.data) return;
    const { high, say, wheel } = it.data;
    if (Number.isFinite(high)) is.high = Math.min(high, 1e6);
    if (Number.isFinite(wheel)) is.wheel += Math.max(-5000, Math.min(5000, wheel));
    if (typeof say === 'string' && navigator.userActivation?.isActive) {
        is.said += 1;
        is.words = say.slice(0, 2000);
    }
    document.title = 'nova ' + encodeURIComponent(JSON.stringify(is));
});
</script>";

/// The address of such a page. `style` names the colours of it, `--ground` and `--words` among them, and `letters` is the font that it calls Geist. `wide`: so wide it is laid
/// out while nobody has it in front of them. None: it is too long.
pub fn shut_in(html: &str, style: &str, letters: &[u8], wide: u32) -> Option<String> {
    if html.len() > LONGEST {
        return None;
    }
    let code = |it: &[u8]| base64::engine::general_purpose::STANDARD.encode(it);
    let letters = if letters.is_empty() {
        String::new()
    } else {
        format!("@font-face{{font-family:Geist;font-weight:100 900;src:url(data:font/woff2;base64,{})}}", code(letters))
    };
    let inside = format!("{INSIDE}<script>{{{TAKEN}}}</script><style>{letters}{style}{LOOKS}</style>{html}")
        .replace('&', "&amp;")
        .replace('"', "&quot;");
    let page = format!(
        "<!doctype html><meta charset=utf-8><meta http-equiv=Content-Security-Policy content=\"{LAW}\"><style>\
         html,body{{margin:0;height:100%;overflow:hidden}}iframe{{display:block;border:0;width:min(100%,{wide}px);height:100%}}\
         @media (max-width:1279px){{iframe{{width:100%}}}}</style>\
         <iframe sandbox=allow-scripts srcdoc=\"{inside}\"></iframe>{AROUND}"
    );
    Some(format!("{HEAD}{}", code(page.as_bytes())))
}

/// What such a page says of itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shut {
    /// How high all of it is, in its own points.
    pub high: f64,
    /// Which word of the person this is, counted from 1, and the word. It is text and nothing else.
    pub said: (u64, String),
    /// How far the wheel went over it, all together, where the page itself had no use for it.
    pub wheel: f64,
}

impl Shut {
    pub fn read(title: &str) -> Option<Self> {
        let mut bytes = Vec::new();
        let mut rest = title.strip_prefix(MARK)?.bytes();
        while let Some(it) = rest.next() {
            bytes.push(if it == b'%' {
                let digits = [rest.next()?, rest.next()?];
                u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 16).ok()?
            } else {
                it
            });
        }
        let it: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        Some(Self {
            high: it["high"].as_f64()?.clamp(0.0, 1e6),
            said: (it["said"].as_u64()?, it["words"].as_str()?.chars().filter(|it| is_seen(*it)).take(SAYS).collect()),
            wheel: it["wheel"].as_f64()?.clamp(-1e9, 1e9),
        })
    }
}

/// A sign that nobody sees could tell an agent what the person does not know they send. What joins an emoji stays.
fn is_seen(it: char) -> bool {
    let hidden = matches!(it, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0e}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}');
    it == '\n' || !it.is_control() && !hidden
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_page_says_is_text_and_no_longer_than_it_may_be() {
        let is = |words: &str| {
            format!("nova %7B%22high%22%3A12%2C%22said%22%3A1%2C%22words%22%3A%22{words}%22%2C%22wheel%22%3A0%7D")
        };
        let shut = Shut::read(&is("Zur%C3%BCck%5Cu001b%5Bm%5Cn2")).expect("it reads");
        assert_eq!((shut.high, shut.said), (12.0, (1, "Zurück[m\n2".into())));
        let hidden = "a%E2%80%AEb%E2%80%8Bc%F3%A0%81%81d%E2%81%A6e%F0%9F%91%A9%E2%80%8D%F0%9F%92%BB";
        assert_eq!(Shut::read(&is(hidden)).expect("it reads").said.1, "abcde👩\u{200d}💻");
        let far = Shut::read("nova {\"high\":1e300,\"said\":0,\"words\":\"\",\"wheel\":-1e308}").expect("it reads");
        assert_eq!((far.high, far.wheel), (1e6, -1e9), "no number that is none any more in a window");
        assert_eq!(Shut::read(&is(&"x".repeat(3_000))).expect("it reads").said.1.len(), SAYS);
        for title in ["Orders", "nova", "nova %7", "nova %zz", "nova {}"] {
            assert_eq!(Shut::read(title), None, "{title}");
        }
    }

    #[test]
    fn a_page_cannot_write_itself_out_of_its_frame() {
        let whole = shut_in("\"></iframe><script>top.x=1</script>&quot;", "", &[], 600).expect("it is short");
        let (_, code) = whole.split_once("base64,").expect("an address");
        let page =
            String::from_utf8(base64::engine::general_purpose::STANDARD.decode(code).expect("letters")).expect("text");
        assert_eq!(page.matches("</iframe>").count(), 2, "its own is within the quotes");
        assert!(page.contains("&quot;></iframe><script>top.x=1</script>&amp;quot;\"></iframe>"));
        assert_eq!(shut_in(&"x".repeat(LONGEST + 1), "", &[], 600), None);
    }
}
