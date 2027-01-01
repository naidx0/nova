//! The person signs out of something at one computer. Where somebody is in on more of theirs it is meant for all of them: one
//! question says so, and has the way for this one alone. With one computer nobody is asked more than before.

use std::rc::Rc;

use nova_desk::signed::{What, own};

use crate::float::{Ask, Yes};
use crate::nova::Nova;
use crate::start::Icon;

pub struct Out {
    /// The computer that it was pressed for.
    pub at: usize,
    pub what: What,
    pub sign: Icon,
    /// As people call it.
    pub name: String,
    /// What the question says besides.
    pub line: String,
    /// It is asked with one computer, too.
    pub always: bool,
}

/// What they said, for whoever signs out of it at this computer.
pub struct Said {
    what: What,
    others: Vec<usize>,
    /// The question that stands there. Nothing where nobody was asked, or where they said only this one.
    pub yes: Option<Yes>,
}

impl Said {
    /// Nothing is in the way at this computer, so the others hear it now, and the question goes.
    pub fn goes(self, nova: &mut Nova) {
        nova.act(|d| d.sign_out(&self.what, &self.others));
        if let Some(yes) = self.yes {
            yes.leaves(nova);
        }
    }
}

/// `does`: signs out of it at this computer. Gives the number of the question, if there is one.
pub fn asks(nova: &mut Nova, it: Out, does: impl Fn(&mut Nova, Said) + 'static) -> Option<u64> {
    let Out { at, what, sign, name, line, always } = it;
    let (d, does) = (&nova.desk, Rc::new(does));
    let others = d.in_too(&what, at);
    let only = {
        let (what, does) = (what.clone(), does.clone());
        move |n: &mut Nova| does(n, Said { what: what.clone(), others: vec![], yes: None })
    };
    if others.is_empty() && !always {
        only(nova);
        return None;
    }
    let on = if others.is_empty() { vec![at] } else { own(d) };
    let aside = (!others.is_empty()).then(|| {
        let does = move |n: &mut Nova| {
            n.shut_over();
            only(n);
        };
        (format!("Only on {}", d.nick(at)), Rc::new(does) as Rc<dyn Fn(&mut Nova)>)
    });
    let ask = Ask {
        sign,
        title: d.asks_sign_out(&name, &on),
        line,
        aside,
        yes: "Sign out",
        does: Box::new(move |n, yes| does(n, Said { what, others, yes: Some(yes) })),
        ..Ask::default()
    };
    Some(nova.yes_or_no(ask))
}
