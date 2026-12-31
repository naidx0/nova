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

/// What every small page has without a word from its agent: Nova's letters, spaces and parts. See `kit/`.
const KIT: [&str; 2] = [include_str!("kit/measures.css"), include_str!("kit/kit.css")];
const HANDS: &str = include_str!("kit/kit.js");
/// An engine takes no longer address: Windows says 2 MB.
const ADDRESS: usize = 2_000_000;

/// Hears only its own frame, and believes it no number and no word more than it must. What the person says needs a press of
/// theirs, which the kit in the frame saw: for the engine it is also one when the window runs something here. All that needs a
/// press comes on a line that the kit alone holds. Its end is the first thing that the frame sends, before anything of the
/// agent is there, and no word of it stands anywhere: the frame can read the address of this page.
/// Where the frame has a program of its own the engine can hear of the press after that line does, so a word waits for it.
/// What the window tells takes back the press before, so no word can come from new data. The kit says so on that same line
/// before the page hears it.
const AROUND: &str = "
let pressed = -1e9, line, waits = [];
const is = { high: 0, said: 0, words: '', wheel: 0, opens: 0, did: 0 };
const tells = () => { document.title = 'nova ' + encodeURIComponent(JSON.stringify(is)); };
const goes = (left) => {
    if (navigator.userActivation?.isActive) waits.forEach((does) => (does(), tells()));
    else if (left) return void setTimeout(goes, 20, left - 1);
    waits = [];
};
const asks = ({ data: { press, back, say, open } }) => {
    if (press) return void (pressed = performance.now());
    if (back) return void (pressed = -1e9);
    if (performance.now() - pressed > 5000) return;
    const none = !waits.length;
    if (open) waits.push(() => { is.opens += 1; });
    if (typeof say === 'string') waits.push(() => { is.said += 1; is.words = say.slice(0, 2000); });
    if (none) goes(50);
};
addEventListener('message', (it) => {
    if (it.source !== document.querySelector('iframe')?.contentWindow) return;
    if (!line) {
        line = it.ports[0] ?? {};
        return void (line.onmessage = asks);
    }
    if (typeof it.data !== 'object' || !it.data) return;
    const { high, wheel, did } = it.data;
    if (Number.isFinite(high)) is.high = Math.min(high, 1e6);
    if (Number.isFinite(wheel)) is.wheel += Math.max(-5000, Math.min(5000, wheel));
    if (Number.isFinite(did)) is.did = did;
    tells();
});
</script>";

/// One small page, before an engine has it.
#[derive(Clone, Copy, Default)]
pub struct Small<'a> {
    pub html: &'a str,
    /// Names the colours of it, `--ground` and `--words` among them.
    pub style: &'a str,
    /// The font that it calls Geist.
    pub letters: &'a [u8],
    /// So wide it is laid out while nobody has it in front of them.
    pub wide: u32,
    /// It stands by itself, as wide and high as there is room, and not in the talk.
    pub whole: bool,
    /// What its file says, as JSON.
    pub data: Option<&'a str>,
}

/// The address of such a page in the talk. None: it is too long.
pub fn shut_in(html: &str, style: &str, letters: &[u8], wide: u32) -> Option<String> {
    Small { html, style, letters, wide, ..Small::default() }.address()
}

impl Small<'_> {
    /// None: it is too long.
    pub fn address(self) -> Option<String> {
        let Self { html, style, letters, wide, whole, data } = self;
        if html.len() > LONGEST || data.is_some_and(|it| it.len() > LONGEST) {
            return None;
        }
        let code = |it: &[u8]| base64::engine::general_purpose::STANDARD.encode(it);
        let letters = if letters.is_empty() {
            String::new()
        } else {
            format!(
                "@font-face{{font-family:Geist;font-weight:100 900;src:url(data:font/woff2;base64,{})}}",
                code(letters)
            )
        };
        let [measures, looks] = KIT;
        let (stands, has) = (if whole { "whole" } else { "talk" }, if data.is_some() { " data-data" } else { "" });
        // Nothing in it can end the element that it stands in.
        let data = data.map_or(String::new(), |it| {
            format!("<script type=application/json id=nova-data>{}</script>", it.replace('<', "\\u003c"))
        });
        let inside = format!(
            "<!doctype html><html lang=en data-in={stands}{has}><meta charset=utf-8><script>{{{TAKEN}}}</script>\
             <style>{letters}</style><style id=nova-look>{style}</style><style>{measures}{looks}</style>\
             {data}<script>{{{HANDS}}}</script>{html}"
        )
        .replace('&', "&amp;")
        .replace('"', "&quot;");
        let wide = if whole { "100%".to_owned() } else { format!("min(100%,{wide}px)") };
        let page = format!(
            "<!doctype html><meta charset=utf-8><meta http-equiv=Content-Security-Policy content=\"{LAW}\"><style>\
             html,body{{margin:0;height:100%;overflow:hidden}}iframe{{display:block;border:0;width:{wide};height:100%}}\
             @media (max-width:1439px){{iframe{{width:100%}}}}</style>\
             <script>{AROUND}<iframe sandbox=allow-scripts srcdoc=\"{inside}\"></iframe>"
        );
        Some(format!("{HEAD}{}", code(page.as_bytes()))).filter(|it| it.len() < ADDRESS)
    }
}

/// What the window tells such a page, the only thing that ever goes into it: how Nova looks now, what its file says now, and
/// more of itself while the agent still writes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    pub style: Option<String>,
    /// JSON.
    pub data: Option<serde_json::Value>,
    pub html: Option<String>,
}

impl Told {
    /// What the page around the frame runs. `n` comes back as `Shut::did` when the frame has done it.
    #[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code, reason = "no engine here"))]
    pub fn as_script(&self, n: u64) -> String {
        let mut it = serde_json::Map::new();
        for (name, words) in [("style", &self.style), ("html", &self.html)] {
            words.iter().for_each(|words| _ = it.insert(name.into(), words.as_str().into()));
        }
        self.data.iter().for_each(|data| _ = it.insert("data".into(), data.clone()));
        let all = serde_json::json!({ "nova": it, "n": n });
        format!("(document.querySelector('iframe').contentWindow.postMessage({all}, '*'), 1)")
    }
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
    /// How often the person asked in it for all of it.
    pub opens: u64,
    /// The last thing it was told that it has done.
    pub did: u64,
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
            opens: it["opens"].as_u64().unwrap_or(0),
            did: it["did"].as_u64().unwrap_or(0),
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

    include!("../tests/pages/kit/all.rs");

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

    /// What the page around it has said after this, without an engine of the web.
    fn around(does: &str) -> String {
        let page = include_str!("shut_tests.js");
        let around = AROUND.trim_end().trim_end_matches("</script>");
        nova_program::run(
            "",
            || false,
            |_, _| Ok(serde_json::Value::Null),
            &format!("{page}\n{around}\nbegins();{does}"),
        )
        .expect("it runs")
    }

    /// On Windows the frame has a program of its own. That somebody pressed goes from there by the engine, and what the page
    /// says of it straight to the page around it, so either can be the first.
    #[test]
    fn a_word_that_is_here_before_the_engine_knows_of_the_press_is_not_lost() {
        let late = "comes(press, press, says('one'), says('two'), opens); passes(60); const early = heard();
            engine.isActive = true; passes(60); return `${early}|${heard()}`";
        assert_eq!(around(late), "0  0|2 two 1");
        let known = "engine.isActive = true; comes(press, press, says('one')); return heard()";
        assert_eq!(around(known), "1 one 0", "and nobody waits when it knows");
    }

    /// Two have to say so: the kit, which saw it, and the engine.
    #[test]
    fn nothing_is_said_without_a_press() {
        for (what, does) in [
            ("nobody pressed", "engine.isActive = true; comes(says('one'), opens);"),
            ("the engine knows of none", "comes(press, says('one'), opens);"),
            ("it was long ago", "comes(press); passes(5001); engine.isActive = true; comes(says('one'), opens);"),
            ("new data came since", "comes(press); engine.isActive = true; comes(back, says('one'), opens);"),
        ] {
            assert_eq!(
                around(&format!("{does} passes(3000); engine.isActive = true; passes(3000); return heard()")),
                "0  0",
                "{what}"
            );
        }
        let rests = "comes(press, says('one')); passes(6000); return later.length";
        assert_eq!(around(rests), "0", "and it does not look for one for ever");
    }

    /// Twelve answers as they come: `kit/plain.html` has no class at all, and `watch` has a file.
    #[test]
    fn the_twelve_pages_are_short_enough_and_no_word_of_the_kit_calls_anybody() {
        for (name, html, data) in EXAMPLES {
            for whole in [false, true] {
                let small = Small { html, style: ":root{}", letters: &[7; 70_000], wide: 704, whole, data };
                assert!(small.address().is_some(), "{name}");
            }
        }
        assert_eq!(EXAMPLES.len(), 12);
        assert!(EXAMPLES.iter().any(|(name, html, _)| *name == "plain" && !html.contains("class")));
        for part in KIT.iter().chain(&[HANDS]) {
            let calls = ["http:", "https:", "url(", "@import", "fetch", "eval", "innerHTML", "</"];
            let known = part.replace("http://www.w3.org/2000/svg", "");
            assert_eq!(calls.iter().find(|it| known.contains(**it)), None);
        }
        // To look at them: `NOVA_KIT=<folder>`, with one file of `--ground: ...` for each look in it.
        let Some(to) = std::env::var_os("NOVA_KIT").map(std::path::PathBuf::from) else { return };
        for look in std::fs::read_dir(&to).expect("the folder").flatten().map(|it| it.path()) {
            if look.extension().is_none_or(|it| it != "look") {
                continue;
            }
            let style = std::fs::read_to_string(&look).expect("a look");
            let letters = std::fs::read("../../assets/fonts/Geist.woff2").expect("its letters");
            for (name, html, data) in EXAMPLES {
                for whole in [false, true] {
                    let small = Small { html, style: &style, letters: &letters, wide: 1280, whole, data };
                    let file = format!(
                        "{name}-{}-{}.url",
                        look.file_stem().expect("a name").display(),
                        if whole { "whole" } else { "talk" }
                    );
                    std::fs::write(to.join(file), small.address().expect("it is short")).expect("it is written");
                }
            }
        }
    }
}
