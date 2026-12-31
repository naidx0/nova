//! The small box behind a sign, one kind for all of Nova. Its colour says what kind of thing it is and nothing else, so a list
//! of one kind has one colour.

// `ui!` takes for a sign what is called `Icon` here: that of any set, for a line of a menu knows its own no more by name.
use stencil_icons::{AnyIcon as Icon, IconSet};
use stencil_ui::{Document, NodeId, ui};

/// What kind of thing it is. `--of-…` in tokens.css has the colour of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// Pages, sites and services.
    Web,
    /// Files, folders and the library.
    Files,
    /// Passwords and sign-ins.
    Keys,
    /// Computers, phones and the windows on them.
    Computers,
    /// Agents, their helpers, plans and plugins.
    Agents,
    /// What Nova knows.
    Memory,
    /// How Nova looks.
    Looks,
    /// Letters, messages and what calls.
    Letters,
}

impl Of {
    pub const ALL: [Self; 8] =
        [Self::Web, Self::Files, Self::Keys, Self::Computers, Self::Agents, Self::Memory, Self::Looks, Self::Letters];

    pub fn key(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Files => "files",
            Self::Keys => "keys",
            Self::Computers => "computers",
            Self::Agents => "agents",
            Self::Memory => "memory",
            Self::Looks => "looks",
            Self::Letters => "letters",
        }
    }
}

/// A sign of Nova's own, white on the colour of its kind.
pub fn boxed(doc: &mut Document, at: NodeId, of: Of, sign: impl IconSet) -> NodeId {
    let sign = sign.any();
    ui!(retain doc, at => <i class="boxed" data-of={of.key()} style={format!("--of: var(--of-{})", of.key())} aria-hidden="true"><i:{sign}/></i>)
}

/// Nova's own sign on the colour of its kind. One without a kind is the sign of somebody else.
pub fn sign_of(doc: &mut Document, at: NodeId, of: Option<Of>, sign: impl IconSet) -> NodeId {
    let sign = sign.any();
    match of {
        Some(of) => boxed(doc, at, of, sign),
        None => theirs(doc, at, |doc, at| ui!(retain doc, at => <i:{sign}/>)),
    }
}

/// Room for what is somebody else's: its own sign on a quiet ground. What comes into it is 16 as well.
pub fn theirs(doc: &mut Document, at: NodeId, sign: impl Fn(&mut Document, NodeId) -> NodeId) -> NodeId {
    ui!(retain doc, at => <i class="boxed theirs" aria-hidden="true">{|doc: &mut Document, at| sign(doc, at)}</i>)
}

#[cfg(test)]
mod tests {
    use nova_desk::Ground;
    use stencil_ui::Tag;
    use stencil_ui::color::Rgb8;

    use super::*;
    use crate::looks_tests::wears;
    use crate::start::Icon;
    use crate::tests::Screen;

    const SIGNS: [Icon; 8] = [
        Icon::Globe,
        Icon::FileText,
        Icon::Plug,
        Icon::Macbook,
        Icon::Cell,
        Icon::Memories,
        Icon::Settings,
        Icon::Inbox,
    ];

    /// All eight in a row, and behind them one of somebody else, on the page.
    fn row(s: &mut Screen) -> Vec<NodeId> {
        let doc = &mut s.window.ui;
        let (body, row) = (doc.body(), doc.create(Tag::Div));
        doc.set_style(row, "position: fixed; left: 40px; top: 60px; z-index: 999; display: flex; gap: 12px; padding: 20px; background: var(--page); color: var(--words)");
        doc.append(body, row);
        let place = |doc: &mut Document| {
            let at = doc.create(Tag::Div);
            doc.append(row, at);
            at
        };
        let mut all: Vec<_> = Of::ALL
            .into_iter()
            .zip(SIGNS)
            .map(|(of, sign)| {
                let at = place(doc);
                boxed(doc, at, of, sign)
            })
            .collect();
        let at = place(doc);
        all.push(theirs(doc, at, |doc, at| ui!(retain doc, at => <i:claude/>)));
        s.run(400.0);
        all
    }

    /// The colours at the edge of a box, where no sign lies: from its upper left to its lower right.
    fn ground(s: &mut Screen, node: NodeId) -> Vec<Rgb8> {
        let [x, y, w, h] = s.rect(node);
        let (image, scale) = (s.image(), s.window.ui.scale);
        [0.14, 0.86]
            .map(|at| image.pixel(((x + w * at) * scale) as u32, ((y + h * at) * scale) as u32).rgb())
            .into_iter()
            .collect()
    }

    #[test]
    fn one_box_is_28_wide_with_its_sign_in_the_middle() {
        let mut s = Screen::new();
        for node in row(&mut s) {
            let [x, y, w, h] = s.rect(node);
            assert_eq!([w, h], [28.0, 28.0]);
            let sign = s.window.ui.children(node).first().copied().map(|it| s.rect(it));
            assert_eq!(sign, Some([x + 6.0, y + 6.0, 16.0, 16.0]));
        }
    }

    /// 3 to 1 for a sign (WCAG 2, 1.4.11), also where its box is lightest.
    #[test]
    fn each_kind_has_a_colour_of_its_own_and_a_sign_can_be_read_on_it_in_every_look() {
        let mut s = Screen::new();
        let all = row(&mut s);
        let mut wrong = vec![];
        for look in Ground::ALL {
            wears(&mut s, look);
            let mut seen: Vec<Rgb8> = vec![];
            for (n, node) in all.iter().enumerate() {
                let what = format!("{} in {}", Of::ALL.get(n).map_or("theirs", |it| it.key()), look.name());
                let its = ground(&mut s, *node);
                for on in &its {
                    let is = Rgb8([255; 3]).contrast(*on);
                    if is < 3.0 {
                        wrong.push(format!("{what}: {is:.2}"));
                    }
                }
                let far = |a: Rgb8, b: Rgb8| (0..3).map(|c| i32::from(a.0[c].abs_diff(b.0[c]))).sum::<i32>();
                if far(its[0], its[1]) < 20 {
                    wrong.push(format!("{what} is flat: {its:?}"));
                }
                wrong
                    .extend(seen.iter().filter(|it| far(**it, its[0]) < 40).map(|it| format!("{what} is like {it:?}")));
                seen.push(its[0]);
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// `NOVA_PICTURES=<folder>`: all of them in each look.
    #[test]
    #[ignore = "pictures to look at"]
    fn pictures_of_the_boxes() {
        let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&folder).unwrap();
        let mut s = Screen::new();
        row(&mut s);
        for look in Ground::ALL {
            wears(&mut s, look);
            s.picture(&folder.join(format!("boxed-{}.png", look.key())));
        }
    }
}
