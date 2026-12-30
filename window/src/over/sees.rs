//! What Nova sees from over a program: the window that was in front, by its name on a chip. It is pictured when the person
//! sends, never before, and the picture stands in the talk under that name.

use nova_model::{How, ThingId};
use nova_windows::Open;
use stencil_ui::{Document, NodeId, ui};

use crate::news::News;
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;
use crate::{talk, windows};

#[derive(Default)]
pub struct Front {
    it: Option<Open>,
    /// The person took it off.
    off: bool,
    /// The system does not let Nova see it yet.
    pub(super) shut: bool,
    /// It is being pictured, and the words wait for that.
    takes: bool,
}

/// The person came to the small window: what lies in front below it now.
pub fn looks(nova: &mut Nova) {
    let (now, shut) = (windows::front(nova), windows::blind(nova));
    let front = nova.my::<Front>();
    let same = front.it.as_ref().map(|it| it.id) == now.as_ref().map(|it| it.id);
    (front.it, front.off, front.shut) = (now, front.off && same, shut);
}

pub fn changed(news: &News) -> bool {
    news.own::<Front>()
}

/// In the box: the window that goes along. A press leaves it out, or takes it in again.
pub fn along(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let Front { it, off, shut, .. } = nova.see::<Front>();
    let title = match (shut, off) {
        (true, _) => "Nova answers without it too. A press shows what your Mac has to allow",
        (_, true) => "Nova does not see this",
        _ => "Nova sees this when you send. Press to leave it out",
    };
    ui!(retain doc, at =>
        <div class="along-place">
            if let Some(it) = it {
                <button id="over-sees" class="act bare along" class:off={*off} aria-pressed={(!shut && !off).to_string()} title={title}
                    on:click={press(|n| {
                        let front = n.my::<Front>();
                        if front.shut { return super::rights::shows(n); }
                        front.off ^= true;
                        n.focus_box();
                    })}><i:monitor/><span class="fades">{if *shut { format!("Let Nova see {}", it.program) } else { it.name.clone() }}</span></button>
            }
        </div>
    )
}

/// Before the words go out. True: they go as soon as the picture is there.
pub fn takes_along(nova: &mut Nova, thing: ThingId, how: Option<How>) -> bool {
    if !nova.small || nova.desk.paper(thing).text.trim().is_empty() {
        return false;
    }
    // Nobody could answer: that is seen to in the large window, and the words wait here.
    if nova.desk.nobody(thing) {
        super::into(nova);
        return true;
    }
    let front = nova.my::<Front>();
    let goes = !front.shut && !front.off;
    let Some(it) = front.it.take_if(|_| goes) else { return front.takes };
    front.takes = true;
    let (picture, folder, post) = (windows::pictures(nova, it.id), nova.data.join("pasted"), nova.post());
    std::thread::spawn(move || {
        let kept = picture().and_then(|png| {
            let to = folder.join(called(&it));
            std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&to, png)).map_err(|why| why.to_string())?;
            Ok(to)
        });
        post.send(move |n| {
            n.my::<Front>().takes = false;
            match kept {
                Ok(to) => talk::put(n, thing, vec![to]),
                Err(why) => n.tell(format!("Sent without a picture of {}. {why}", it.program)),
            }
            windows::lends(n, &it, thing);
            talk::send_as(n, thing, None, how);
        });
    });
    true
}

/// With its time it goes to another computer as it is: that one keeps 60 signs.
const NAME: usize = 46;

/// "Pages, Letter to Ada 14.32.05.png": what stands in the talk, and what the agent reads.
fn called(it: &Open) -> String {
    let both = if it.name == it.program { it.name.clone() } else { format!("{}, {}", it.program, it.name) };
    let plain: String = both.chars().filter(|c| !c.is_control() && !r#"\/:*?"<>|"#.contains(*c)).take(NAME).collect();
    format!("{} {}.png", plain.trim(), chrono::Local::now().format("%H.%M.%S"))
}
