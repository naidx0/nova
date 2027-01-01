//! The command line and the two regular runs use the same days. Only a
//! deliberate plant expects a failure. An open incident still fails a run.
use crate::{Result, Weather, company, world::Paired};

pub struct Family {
    pub name: &'static str,
    pub count: usize,
    pub play: fn(&Paired, u64, &str, &[usize], bool) -> Result<()>,
    pub cases: &'static [(&'static str, &'static str)],
}

pub const DAYS: &[Family] = &[
    Family {
        name: "handoff",
        count: 3,
        play: crate::handoff::run,
        cases: &[
            ("send", "ok"),
            ("take", "ok"),
            ("both", "ok"),
            ("leave", "ok"),
            ("substitute", "guest"),
            ("skip", "draft"),
        ],
    },
    Family {
        name: "shelf",
        count: 4,
        play: crate::shelf::run,
        cases: &[
            ("shop", "ok"),
            ("restock", "ok"),
            ("remote", "ok"),
            ("queue", "ok"),
            ("copied", "route"),
            ("charged", "doubled"),
            ("lefton", "server"),
            ("twice", "doubled"),
            ("old", "server"),
        ],
    },
    Family {
        name: "plan",
        count: 5,
        play: crate::plan::run,
        cases: &[
            ("shop", "ok"),
            ("old", "plan"),
            ("two", "ok"),
            ("three", "ok"),
            ("lose", "plan"),
            ("unsent", "press"),
            ("answer", "ok"),
            ("other", "plan"),
            ("retry", "ok"),
            ("past", "plan"),
            ("tell", "ok"),
            ("quiet", "plan"),
            ("power", "ok"),
            ("again", "plan"),
        ],
    },
    Family {
        name: "errand",
        count: 4,
        play: crate::errand::run,
        cases: &[
            ("stale", "errand"),
            ("inbox", "ok"),
            ("done", "ok"),
            ("away", "ok"),
            ("phone", "ok"),
            ("wrong", "inbox"),
            ("second", "ok"),
        ],
    },
    Family {
        name: "draft",
        count: 4,
        play: crate::draft::run,
        cases: &[
            ("both", "ok"),
            ("erase", "draft"),
            ("desk", "ok"),
            ("phone", "ok"),
            ("hide", "draft"),
            ("carry", "ok"),
            ("frozen", "draft"),
            ("revise", "ok"),
            ("noack", "wait"),
            ("unsaved", "lost"),
        ],
    },
    Family {
        name: "inbox",
        count: 5,
        play: crate::inbox::run,
        cases: &[
            ("clean", "ok"),
            ("hide", "inbox"),
            ("wrong", "inbox"),
            ("return", "inbox"),
            ("swapped", "inbox"),
            ("distant", "ok"),
            ("details", "ok"),
            ("stated", "ok"),
            ("flatten", "inbox"),
        ],
    },
    Family {
        name: "stream",
        count: 3,
        play: crate::stream::run,
        cases: &[
            ("tunnel", "ok"),
            ("cold", "ok"),
            ("sleep", "ok"),
            ("slow", "ok"),
            ("phone", "ok"),
            ("laptop", "ok"),
            ("owner", "ok"),
            ("hole", "hole"),
            ("brief", "ok"),
            ("platform", "ok"),
            ("gaps", "hole"),
        ],
    },
    Family {
        name: "pocket",
        count: 4,
        play: crate::pocket::run,
        cases: &[("tunnel", "ok"), ("drop", "pocket"), ("live", "pocket"), ("guest", "ok"), ("repeat", "pocket")],
    },
    Family {
        name: "home",
        count: 1,
        play: crate::home::run,
        cases: &[("local", "ok"), ("thread", "ok"), ("same", "ok"), ("direct", "ok"), ("hole", "handoff")],
    },
    Family {
        name: "visit",
        count: 4,
        play: crate::visit::run,
        cases: &[("end", "ok"), ("leave", "ok"), ("sleep", "ok"), ("before", "guest"), ("after", "guest")],
    },
    Family {
        name: "till",
        count: 1,
        play: crate::till::run,
        cases: &[("close", "ok"), ("twice", "terminal"), ("skip", "terminal")],
    },
];

pub fn list(seed: u64) {
    println!("ok budget {seed}");
    for (name, _) in Weather::ALL {
        println!("ok round {seed} {name} 1");
        println!("ok weather {seed} {name}");
    }
    for mode in ["day", "company", "voices"] {
        println!("ok {mode} {seed} clean");
    }
    println!("lost day {seed} lost");
    println!("author voices {seed} author");
    for plant in company::FAULTS {
        println!("{plant} company {seed} {plant}");
    }
    for day in DAYS {
        for (case, expected) in day.cases {
            println!("{expected} {} {seed} {case}", day.name);
        }
    }
    println!("ok trace {seed} clear 17:3:0:PhoneDraft");
    for (step, plant, alarm) in [
        ("20:4:0:PhoneRead", "misread", "copy"),
        ("21:3:0:PhoneName", "misname", "name"),
        ("22:4:0:PhoneLeave", "stay", "leave"),
    ] {
        println!("ok trace {seed} clear {step}");
        println!("{alarm} trace {seed} clear {step} {plant}");
    }
    println!("draft trace {seed} clear 17:3:0:PhoneDraft early");
    println!("silent trace {seed} host 36:2:0:StopCall mute");
    for step in ["36:2:0:Answer", "19:2:0:Later", "83:3:0:InboxUndo"] {
        println!("answer trace {seed} host {step} over");
    }
    println!("stale trace {seed} window 19:2:0:PlanTell shadow");
    for plant in ["mute-once", "mute-twice"] {
        println!("player trace {seed} host 36:2:0:StopCall {plant}");
    }
    println!("player trace {seed} host 36:2:0:StopCall,37:0:1:Move flicker");
}
