//! How a test gives an agent's work to a page and gets its answer. The same on every system.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nova_pages::*;

use crate::world::World;

impl World {
    /// Starts something and hands back where its answer will be.
    pub fn start(&self, id: PageId, want: Want, limit: Duration) -> Rc<RefCell<Option<(Instant, Answer)>>> {
        self.begins(id, Ask { by: self.agent, want, limit, alone: None })
    }

    fn begins(&self, id: PageId, ask: Ask) -> Rc<RefCell<Option<(Instant, Answer)>>> {
        let slot = Rc::new(RefCell::new(None));
        let into = slot.clone();
        self.pages.ask(id, ask, move |answer| {
            assert!(into.borrow_mut().replace((Instant::now(), answer)).is_none(), "answered twice");
        });
        slot
    }

    pub fn ask(&self, id: PageId, want: Want) -> Answer {
        let slot = self.start(id, want, Duration::from_secs(18));
        self.until("an answer", || slot.borrow().is_some());
        slot.take().expect("an answer").1
    }

    /// `alone`: nobody sits at the agent.
    pub fn ask_as(&self, id: PageId, want: Want, alone: Option<Alone>) -> Answer {
        let slot = self.begins(id, Ask { by: self.agent, want, limit: Duration::from_secs(18), alone });
        self.until("an answer", || slot.borrow().is_some());
        slot.take().expect("an answer").1
    }

    pub fn run(&self, id: PageId, program: &str) -> Answer {
        self.ask(id, Want::Run { program: program.into(), folder: None })
    }

    /// Runs a program that has to end well.
    #[track_caller]
    pub fn does(&self, id: PageId, program: &str) -> String {
        let answer = self.run(id, program);
        assert_eq!(answer.end, End::Done, "{}", answer.text);
        answer.text
    }

    /// Runs a program that has to be refused, and gives the reason.
    #[track_caller]
    pub fn fails(&self, id: PageId, program: &str) -> String {
        let answer = self.run(id, program);
        assert_eq!(answer.end, End::Failed, "{}", answer.text);
        answer.text
    }

    /// However it ends: how, what it says, and how many pictures there are.
    pub fn asks(&self, id: PageId, program: &str) -> (End, String, usize) {
        let answer = self.run(id, program);
        (answer.end, answer.text, answer.pictures.len())
    }

    pub fn look(&self, id: PageId, all: bool) -> String {
        let answer = self.ask(id, Want::Look { all, picture: false });
        assert_eq!(answer.end, End::Done, "{}", answer.text);
        answer.text
    }
}
