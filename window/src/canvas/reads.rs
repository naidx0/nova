//! Whether the person can read what an agent drew: beside a talk, with all of a frame in sight. What cannot be read so is said
//! in the answer to the very step that drew it, with what to do.

use std::collections::{HashMap, HashSet};

use stencil_canvas::doc::Doc;
use stencil_canvas::editor::Inspect;
use stencil_canvas::geom::DRect;
use stencil_canvas::model::{Id, Kind, Shape};
use stencil_math::DVec2;

use super::frames::{self, Frame};
use super::sketch::Touches;
use super::{in_sight, names};

/// So many boxes one takes in at once.
const MANY: usize = 12;
/// Lower than this nobody reads letters on a screen, and so high they are well read.
pub const LEAST: f64 = 9.0;
const GOOD: f64 = 12.0;
/// The room that a drawing has beside a talk in a window of 1440, while no pane shows it.
const ROOM: DVec2 = DVec2::new(580.0, 800.0);

fn high(it: &Shape) -> Option<f64> {
    it.kind.text().filter(|it| !it.trim().is_empty())?;
    Inspect::of(it).size.map(f64::from)
}

/// What one ask made anew, or in another size, and how far it moved what was there. Another colour or place does not make words
/// harder to read, but what comes to a frame makes it fuller.
#[derive(Default)]
pub struct New {
    made: HashSet<Id>,
    moved: HashMap<Id, DVec2>,
}

impl New {
    #[cfg(test)]
    pub fn all(its: &HashSet<Id>) -> Self {
        Self { made: its.clone(), ..Self::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.made.is_empty() && self.moved.is_empty()
    }
}

pub fn new(wrote: &Touches) -> New {
    let size = |it: &Shape| match &it.kind {
        Kind::Geo(it) => [it.w, it.h],
        _ => [0.0; 2],
    };
    let is_new =
        |was: &Option<Shape>, is: &Shape| was.as_ref().is_none_or(|was| high(was) != high(is) || size(was) != size(is));
    let by = |was: &Shape, is: &Shape| DVec2::new(is.x - was.x, is.y - was.y);
    let moved = wrote.iter().filter_map(|(id, was, is)| Some((*id, by(was.as_ref()?, is.as_ref()?))));
    New {
        made: wrote
            .iter()
            .filter(|(_, was, is)| is.as_ref().is_some_and(|is| is_new(was, is)))
            .map(|it| it.0)
            .collect(),
        moved: moved.filter(|it| it.1 != DVec2::ZERO).collect(),
    }
}

/// `new`: what this ask made. `own`: what is there from agents. A drawing that the person made is not theirs to divide.
pub fn says(room: Option<DVec2>, all: &Doc, new: &New, own: &HashSet<Id>) -> String {
    let (new, moved) = (&new.made, &new.moved);
    let (room, frames) = (room.unwrap_or(ROOM), frames::in_order(all));
    let mut on: HashMap<Option<Id>, Vec<Id>> = HashMap::new();
    for id in all.paint_order().iter().copied().filter(|it| all.shape(*it).is_some_and(|it| high(it).is_some())) {
        let root = frames::root(all, id);
        if frames::of(all, root).is_none() && !matches!(all.shape(id).map(|it| &it.kind), Some(Kind::Arrow(_))) {
            on.entry(frames::home(all, &frames, root).map(|it| it.id)).or_default().push(id);
        }
    }
    let on = |frame: Option<Id>| on.get(&frame).map(Vec::as_slice).unwrap_or_default();
    // Around a dozen boxes there may be one more, so what holds others does not count.
    let boxes = |its: &[Id]| {
        let its = its.iter().filter(|it| all.shape(**it).is_some_and(|it| names::label(&it.kind).is_some()));
        let its: Vec<_> = its.map(|it| (all.bounds(*it), own.contains(it) || new.contains(it))).collect();
        let holds = |is: &DRect| its.iter().any(|it| it.0 != *is && is.contains_rect(&it.0));
        its.iter().filter(|it| it.1 && !holds(&it.0)).count()
    };
    let is_new = |frame: &Frame| [frame.id, frame.edge].iter().chain(on(Some(frame.id))).any(|it| new.contains(it));
    // It moved, and not with the frame that it is on now. Where it lay before, that frame was not, or there was one.
    let came = |frame: Option<&Frame>, id: &Id| {
        let root = frames::root(all, *id);
        moved.get(&root).is_some_and(|by| {
            let was = all.bounds(root).center() - *by;
            let lay = |it: &Frame| frames::has(&it.lies, was + moved.get(&it.id).copied().unwrap_or_default());
            frame.map_or_else(|| frames.iter().any(lay), |it| !lay(it))
        })
    };
    let (mut many, mut small) = (vec![], None::<(f64, f64, String)>);
    let mut looks = |its: &[Id], zoom: f64, called: String| {
        let mut sizes: Vec<_> = its.iter().filter_map(|it| high(all.shape(*it)?)).collect();
        sizes.sort_by(f64::total_cmp);
        let high = sizes.get(sizes.len() / 2).map_or(f64::MAX, |it| it * zoom);
        if high < small.as_ref().map_or(LEAST, |it| it.0) {
            small = Some((high, zoom, called));
        }
    };
    for frame in &frames {
        let made = is_new(frame);
        if !made && !on(Some(frame.id)).iter().any(|it| came(Some(frame), it)) {
            continue;
        }
        let (its, called) = (on(Some(frame.id)), format!("{:?}", frames::called(all, frame)));
        match boxes(its) {
            count if count > MANY => many.push(format!("{called} has {count} boxes")),
            _ if made => looks(its, frames::fills(&frame.lies, room).zoom, called),
            _ => {}
        }
    }
    let loose = on(None);
    let count = if loose.iter().any(|it| new.contains(it) || came(None, it)) { boxes(loose) } else { 0 };
    let mut says = String::new();
    if count > MANY {
        says += &format!(
            "\nToo much to read at once: {count} boxes are on no frame. Beside the talk one reads about {MANY}. Put a frame \
             around each part, in a row or a grid and not in one column: \
             {{\"add\": \"frame\", \"around\": [\"3f2a\"], \"words\": \"Checkout\"}}."
        );
    } else if frames.is_empty()
        && loose.iter().any(|it| new.contains(it))
        && let Some(it) = all.content()
    {
        looks(loose, in_sight(&it, room).zoom, "it".into());
    }
    if !many.is_empty() {
        says += &format!(
            "\nToo much to read at once: {}. Beside the talk one reads about {MANY}. Make several frames of it, in a row or a \
             grid and not in one column, each with a name of its own: {{\"add\": \"frame\", \"words\": \"Pay\"}}, and then \
             {{\"change\": [\"3f2a\"], \"in\": \"Pay\"}}.",
            many.join(", ")
        );
    }
    if let Some((high, zoom, called)) = small {
        // So large it can be, in tens, with letters as high as these.
        let most = (frames::space(room) * (high / zoom / LEAST) / 10.0).floor() * 10.0;
        says += &format!(
            "\nToo small to read: beside the talk, where all of {called} is in sight, most words are {} points high. With \
             these letters it can be {} wide and {} high: put it closer together, or make several frames of it. Where its \
             shapes have room for larger words, say \"letters\": {}.",
            high.floor(),
            most.x,
            most.y,
            (GOOD / zoom / 2.0).ceil() * 2.0
        );
    }
    says
}

#[cfg(test)]
mod tests {
    use stencil_canvas::editor::{Batch, Editor, Make};
    use stencil_canvas::geom::DRect;
    use stencil_canvas::model::{Form, Snapshot};

    use super::super::agent::Letters;
    use super::super::tests::begun;
    use super::*;

    /// What is said of a drawing that this makes. It says which of it is new, and all of that is from an agent.
    fn says_of(makes: impl FnOnce(&mut Batch) -> (Vec<Id>, Vec<Id>)) -> String {
        let (mut s, _) = begun();
        let mut it = Editor::new(Snapshot::default(), 3);
        let mut fonts = Letters(&mut s.window.ui.fonts);
        let (new, own) = makes(&mut it.batch(&mut fonts));
        let new = New::all(&new.into_iter().collect());
        says(None, it.doc(), &new, &own.into_iter().collect())
    }

    /// So many boxes in rows of four, from here.
    fn boxes(all: &mut Batch, x: f64, many: usize) -> Vec<Id> {
        let one = |n: usize| DRect::new(x + 40.0 + (n % 4) as f64 * 200.0, 40.0 + (n / 4) as f64 * 160.0, 160.0, 100.0);
        let make = |rect, n| Make::Geo { form: Form::Rect, rect, label: format!("Part {n}") };
        (0..many).map(|n| all.add(make(one(n), n), &[]).unwrap()).collect()
    }

    fn framed(all: &mut Batch, x: f64, many: usize, name: &str) -> (Id, Vec<Id>) {
        let frame = frames::adds(all, DRect::new(x, 0.0, 860.0, 860.0), name).unwrap();
        (frame, boxes(all, x, many))
    }

    #[test]
    fn a_dozen_boxes_are_one_look_and_more_are_several_frames() {
        assert_eq!(says_of(|all| (framed(all, 0.0, 12, "Shop").1, vec![])), "");
        let heard = says_of(|all| (framed(all, 0.0, 13, "Shop").1, vec![]));
        assert!(heard.contains("\"Shop\" has 13 boxes") && heard.contains("\"in\": \"Pay\""), "{heard}");
        assert!(!heard.contains("Too small"), "one thing to do is enough: {heard}");
        // Around them there is one more, and on another frame each counts for itself.
        let around = |all: &mut Batch| {
            let mut its = framed(all, 0.0, 12, "Shop").1;
            let rect = DRect::new(20.0, 20.0, 820.0, 820.0);
            its.push(all.add(Make::Geo { form: Form::Rect, rect, label: "Kitchen".into() }, &[]).unwrap());
            its.extend(framed(all, 1_000.0, 12, "Delivery").1);
            (its, vec![])
        };
        assert_eq!(says_of(around), "");
        // Moved there or around it is as good as drawn there: the frame is new.
        let heard = says_of(|all| {
            let (frame, its) = framed(all, 0.0, 20, "Shop");
            (vec![frame], its)
        });
        assert!(heard.contains("\"Shop\" has 20 boxes"), "{heard}");
    }

    /// Who adds one to a drawing of the person does not hear that it is to be divided.
    #[test]
    fn what_the_person_drew_is_not_too_much() {
        let heard = says_of(|all| {
            let mut its = framed(all, 0.0, 16, "Shop").1;
            (its.split_off(15), vec![])
        });
        assert_eq!(heard, "");
        let heard = says_of(|all| {
            let its = framed(all, 0.0, 16, "Shop").1;
            (vec![], its)
        });
        assert_eq!(heard, "", "nothing came");
    }

    #[test]
    fn many_boxes_on_no_frame_get_several() {
        assert_eq!(says_of(|all| (boxes(all, 0.0, 12), vec![])), "");
        let heard = says_of(|all| (boxes(all, 0.0, 13), vec![]));
        assert!(heard.contains("13 boxes are on no frame") && heard.contains("\"around\""), "{heard}");
    }

    /// The words of a frame are looked at with all of that frame in sight, and not with all that there is.
    #[test]
    fn words_that_are_too_small_are_said_for_their_frame() {
        let two = |far: f64| {
            says_of(move |all| {
                let near = framed(all, 0.0, 4, "Shop").1;
                (near.into_iter().chain(framed(all, far, 4, "Delivery").1).collect(), vec![])
            })
        };
        assert_eq!(two(20_000.0), "", "each can be read by itself");
        let heard = says_of(|all| {
            frames::adds(all, DRect::new(0.0, 0.0, 3_000.0, 400.0), "Shop").unwrap();
            (boxes(all, 0.0, 4), vec![])
        });
        assert!(heard.contains("where all of \"Shop\" is in sight") && heard.contains("\"letters\": "), "{heard}");
        // As large as it says the frame can be read, and hardly larger it cannot.
        let number = |after: &str| -> f64 {
            let rest = heard.split_once(after).unwrap_or_else(|| panic!("{heard}")).1;
            rest.split(' ').next().unwrap().parse().unwrap()
        };
        let (wide, high) = (number("it can be "), number("wide and "));
        for (w, h, good) in [(wide, 400.0, true), (900.0, high, true), (wide + 20.0, 400.0, false)] {
            let heard = says_of(|all| {
                frames::adds(all, DRect::new(0.0, 0.0, w, h), "Shop").unwrap();
                (boxes(all, 0.0, 4), vec![])
            });
            assert_eq!(heard.is_empty(), good, "{w} by {h}: {heard}");
        }
        let wide = |all: &mut Batch| {
            let mut its = boxes(all, 0.0, 1);
            its.extend(boxes(all, 9_000.0, 1));
            (its, vec![])
        };
        assert!(says_of(wide).contains("where all of it is in sight"));
    }
}
