//! The Inbox on the phone. What waits, in which order, and what each answer does is `Through`, the same as in the window.
//! Here it becomes rows for a page that only draws. A press names the card as it was read, so it never answers another one.
use nova_desk::{
    Button, Card, Desk, Done, Need, Notice, Press, Shows, Sign,
    came::{FIRST, Id, MOST, One},
    notice::{self, About},
    sends,
    through::{At, Row, Then, Through},
    words,
};
use nova_model::{
    Answer, Does, Kind, Ms, ThingId,
    brain::{DoTalk, Look, MailWay},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::hash::{DefaultHasher, Hash, Hasher};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    /// A row gets large, or small again.
    Turn {
        at: String,
    },
    /// This button of it. What is for good says so first: `sure`.
    Press {
        at: String,
        seen: String,
        button: usize,
        #[serde(default)]
        sure: bool,
    },
    /// The person's own words, with the button that asks for them.
    Reply {
        at: String,
        seen: String,
        button: usize,
        text: String,
    },
    /// The answers that are ticked.
    Ticked {
        at: String,
        seen: String,
    },
    Undo {
        just: u64,
    },
    /// An agent that works.
    Halt {
        thread: ThingId,
    },
    /// What the person sent shows, or does not any more. Nothing is asked for before that.
    Sent {
        on: bool,
    },
    /// More of it.
    Older,
    /// This one needs no answer.
    Settled {
        talk: String,
    },
}

#[derive(Default)]
pub struct Inbox {
    through: Through,
    sent: bool,
}

fn buttons(card: &Card) -> impl Iterator<Item = &Button> {
    card.answers.iter().chain(&card.quiets).chain(&card.own).chain(&card.opens)
}

/// What one has read when one presses. Not the times: they go on by themselves.
fn seen(card: &Card) -> String {
    let mut hash = DefaultHasher::new();
    format!("{} {} {:?} {:?} {:?}", card.title, card.busy, card.shows, card.answers, card.quiets).hash(&mut hash);
    format!("{:x}", hash.finish())
}

/// The page that this only opens. The phone does that itself: nobody else may, after a press.
fn leads<'a>(d: &'a Desk, does: &Press) -> Option<&'a str> {
    let url = match does {
        Press::Decide(id, n) => match d.way(*id, *n)? {
            Does::Open(Kind::Page { url, .. }) => url,
            _ => return None,
        },
        Press::Look(id) => {
            let it = d.decision(*id)?;
            it.url.as_ref().filter(|_| it.about.is_none_or(|(thing, _)| d.thing(thing).is_none()))?
        }
        _ => return None,
    };
    Some(url).filter(|it| it.starts_with("https://") || it.starts_with("http://")).map(|it| &**it)
}

/// Nobody takes it back, and nothing says so but its name.
fn final_one(d: &Desk, does: &Press) -> bool {
    match does {
        Press::Decide(id, n) => d.way(*id, *n) == Some(&Does::Final),
        does => matches!(does, Press::ThrowAway(_)),
    }
}

fn writes(does: &Press) -> bool {
    matches!(does, Press::Write(_) | Press::Own(..))
}

/// It opens something that is only on a computer.
fn elsewhere(d: &Desk, does: &Press) -> bool {
    if let Press::Answer(thing, ask, Answer::Picked(all)) = does {
        // The list of old sessions.
        return **all == [0] && d.questions(*thing).iter().any(|q| q.id == *ask && q.sessions);
    }
    let Press::Decide(id, n) = does else { return false };
    matches!(d.way(*id, *n), Some(Does::Open(_) | Does::Model | Does::Folder)) && leads(d, does).is_none()
}

/// Somebody waits in it, and it may have no card.
fn of_talk(at: &str) -> Option<Id> {
    at.strip_prefix("talk ")?.parse().ok()
}

impl Inbox {
    /// Before each view. Gives when something here is over though nothing happens.
    pub fn turn(&mut self, d: &Desk) -> Option<Ms> {
        let sent = if self.sent { d.came_due() } else { None };
        self.through.turn(d).into_iter().chain(sent).min()
    }

    /// Before what the desk says goes out. What was sent is asked for again as long as it shows.
    pub fn asks(&self, d: &mut Desk) {
        if self.sent && d.came_due().is_some_and(|at| at <= d.now()) {
            d.look_at_came();
        }
    }

    /// Those that nobody answered first, the oldest on top.
    fn sent<'a>(&self, d: &'a Desk) -> Vec<&'a One> {
        let mut all: Vec<_> = d.came().talks().filter(|it| it.mine).collect();
        all.sort_by_key(|it| if d.is_unanswered(it) { (false, it.at) } else { (true, -it.at) });
        all
    }

    fn find(&self, d: &Desk, name: &str) -> Option<At> {
        let away = self.through.away(d).into_iter().map(|(_, need)| At::Away(need));
        let rows =
            self.through.rows(d).into_iter().filter_map(|row| if let Row::At(at) = row { Some(at) } else { None });
        rows.chain(away).find(|at| format!("{at:?}") == name)
    }

    /// The card as it was read. Another one, or other words on it: nothing.
    fn read(&self, d: &Desk, at: &str, was: &str) -> Option<(At, Card)> {
        let at = self.find(d, at)?;
        Some((at, self.through.card(d, at)?)).filter(|(_, card)| seen(card) == was)
    }

    /// Nothing: it is no press of the Inbox, or it is not there any longer.
    pub fn act(&mut self, d: &mut Desk, message: &str) -> Option<Then> {
        let action = serde_json::from_str(message).ok()?;
        d.nova()?;
        Some(match action {
            Action::Turn { at } => {
                let at = self.find(d, &at)?;
                self.through.toggle(at);
                Then::Nothing
            }
            Action::Press { at, seen, button, .. } if of_talk(&at).is_some() => {
                let it = d.notice(About::Talk(of_talk(&at)?)).filter(|it| it.key() == seen)?;
                let it = it.answers.into_iter().nth(button)?;
                let notice::Act::Talk(id, does) = it.does else { return None };
                d.do_talks(vec![id], does, &it.words);
                Then::Nothing
            }
            Action::Press { at, seen, button, sure } => {
                let (_, card) = self.read(d, &at, &seen)?;
                let does = buttons(&card).nth(button).filter(|it| !card.busy && !writes(&it.does))?.does.clone();
                if final_one(d, &does) && !sure || elsewhere(d, &does) || leads(d, &does).is_some() {
                    return None;
                }
                self.through.press(d, &does)
            }
            Action::Reply { at, seen, button, text } => {
                let (_, card) = self.read(d, &at, &seen)?;
                let does = buttons(&card).nth(button).filter(|it| writes(&it.does))?.does.clone();
                self.through.press(d, &does);
                self.through.written(d, &text)
            }
            Action::Ticked { at, seen } => {
                let (at, card) = self.read(d, &at, &seen)?;
                let (At::Need(Need::Asks(thing)), Some(Press::Tick(ask, _))) = (at, card.press(0)) else { return None };
                self.through.answer_ticked(d, thing, *ask)
            }
            Action::Undo { just } => {
                self.through.just(just).filter(|it| it.undo)?;
                self.through.undo(d, just);
                Then::Nothing
            }
            Action::Sent { on } => {
                self.sent = on;
                if on {
                    d.look_for(|it| *it = Look { way: Some(MailWay::Sent), count: FIRST, ..Look::default() });
                }
                Then::Nothing
            }
            Action::Older => {
                d.look_for(|it| it.count = (it.count + FIRST).min(MOST));
                Then::Nothing
            }
            Action::Settled { talk } => {
                let id = self.sent(d).into_iter().find(|it| it.id.to_string() == talk && d.is_unanswered(it))?.id;
                d.do_talks(vec![id], DoTalk::Done, "");
                Then::Nothing
            }
            Action::Halt { thread } => {
                d.can_stop(thread).then(|| d.stop(thread))?;
                Then::Nothing
            }
        })
    }

    /// Nothing came of it, because it was answered in another place meanwhile.
    pub fn is_over(&self, d: &Desk, message: &str) -> bool {
        match serde_json::from_str(message) {
            Ok(Action::Press { at, .. } | Action::Reply { at, .. } | Action::Ticked { at, .. }) => match of_talk(&at) {
                Some(id) => d.notice(About::Talk(id)).is_none(),
                None => self.find(d, &at).is_none(),
            },
            _ => false,
        }
    }

    pub fn view(&self, d: &Desk) -> Option<Value> {
        d.nova()?;
        let (works, learned) = (d.all_at_work(), d.learned());
        let done: Vec<_> = d.done_lately().into_iter().filter(|it| it.0 >= d.today()).collect();
        // The same number as in the window: what holds up work, and who waits for a word of the person.
        let waits = d.needs_me();
        let rows = self.through.rows(d).into_iter().filter_map(|row| match row {
            Row::At(at) => self.row(d, at),
            Row::Just(id) => {
                let it = self.through.just(id)?;
                Some(json!({"just":id, "at":format!("just {id}"), "title":it.title, "chose":it.chose, "undo":it.undo}))
            }
        });
        // Who waits in a chat has no card here. It is read and answered where it was written.
        let talks = d.waiting().filter(|it| it.card.is_none()).map(|it| {
            let url = it.url.as_ref().filter(|it| it.starts_with("https://"));
            let mut row = json!({"at":format!("talk {}", it.id), "talk":it.id.to_string()});
            if let Some(it) = d.notice(About::Talk(it.id)) {
                let answers = it.answers.iter().enumerate().filter_map(|(n, one)| match one.does {
                    notice::Act::Open => Some(json!({"words":one.words, "main":one.main, "url":url?})),
                    _ => Some(json!({"n":n, "words":one.words, "main":one.main})),
                });
                row["seen"] = it.key().into();
                row["notice"] = said(d, &it, answers.collect());
            }
            row
        });
        let away = self.through.away(d);
        let later = (!away.is_empty()).then(|| json!({"at":"later", "kind":"Later", "count":away.len()}));
        let away = away.into_iter().filter_map(|(_, need)| self.row(d, At::Away(need)));
        let sent = self.sent.then(|| {
            let all = self.sent(d).into_iter().map(|it| {
                let feed = d.came().feed(&it.feed).map_or("", |it| &*it.name);
                let to = if it.who.is_empty() { feed.to_owned() } else { format!("To {}", it.who) };
                let url = it.url.as_ref().filter(|it| it.starts_with("https://"));
                json!({"at":format!("sent {}", it.id), "talk":it.id.to_string(), "title":it.title, "to":to, "line":it.line,
                    "then":it.at, "due":d.is_unanswered(it), "url":url})
            });
            json!({"rows":all.collect::<Vec<_>>(), "more":d.came().stream().is_some_and(|it| it.more),
                "looks":!d.is_all_looked(), "note":d.says_of_sent()})
        });
        Some(json!({
            "sent":sent,
            "count":[waits, d.busy_now().len(), learned.len(), done.len()],
            "rows":rows.chain(talks).chain(later).chain(away).collect::<Vec<_>>(),
            "through":(waits == 0).then(|| d.goes_on_without().into_iter().map(|it| (it.before, it.time, it.behind)).collect::<Vec<_>>()),
            "works":works.into_iter().filter_map(|(id, deep)| {
                let it = d.entry(id)?;
                // One that waits for its plan does nothing: it has the sign and the hour of the list, and no clock.
                let limit = it.sign == Sign::Limit;
                let since = d.still(id).map(|quiet| d.now() - quiet).or(d.since(id)).filter(|_| !limit);
                Some(json!({"thread":id, "name":it.name, "does":d.does_now(id), "since":since, "deep":deep,
                    "state":if limit { "limit" } else { "working" }, "stands":it.stands(it.sign)}))
            }).collect::<Vec<_>>(),
            "learned":learned.iter().map(|it| {
                let from = it.from.and_then(|id| d.thing(id));
                let about = if !it.counts() { Some("Not sent to an agent yet") } else { from.map(|it| &*it.name) };
                json!({"text":it.text, "from":about, "thread":from.map(|it| it.id)})
            }).collect::<Vec<_>>(),
            "done":done.into_iter().filter_map(|(at, it)| over(d, at, it)).collect::<Vec<_>>(),
        }))
    }

    fn row(&self, d: &Desk, at: At) -> Option<Value> {
        let name = format!("{at:?}");
        let card = self.through.card(d, at)?;
        let short =
            d.short(&card).into_iter().filter_map(|it| Some((buttons(&card).position(|all| all == it)?, &it.words)));
        let mut row = json!({"at":name, "seen":seen(&card), "who":card.who, "what":card.what,
            "about":card.about, "then":card.made.filter(|_| !card.busy), "goes":card.busy, "short":short.collect::<Vec<_>>()});
        if self.through.open() == Some(at) {
            row["card"] = self.whole(d, &card);
        } else if let At::Need(need) = at {
            // Somebody waits with this letter, or it needs the person. What only came in stays a line.
            let talk = d.waiting().find(|it| it.card.is_some_and(|id| need == Need::Decision(id))).map(|it| it.id);
            let of = talk.map(About::Talk).or_else(|| (!d.is_news(need)).then_some(About::Need(need)));
            if let Some(it) = of.and_then(|of| d.notice(of)) {
                row["notice"] = said(d, &it, it.answers.iter().filter_map(|one| self.reply(d, &card, one)).collect());
            }
        }
        Some(row)
    }

    /// An answer of the notice, as the button of its card that does the same.
    fn reply(&self, d: &Desk, card: &Card, it: &notice::Reply) -> Option<Value> {
        let does = match &it.does {
            notice::Act::Press(does) => does,
            // All of it stands in the card.
            notice::Act::Open => return Some(json!({"words":it.words, "main":it.main, "turns":true})),
            notice::Act::Talk(id, _) => {
                let one = d.notice(About::Talk(*id))?;
                let n = one.answers.iter().position(|all| all.does == it.does)?;
                return Some(
                    json!({"words":it.words, "main":it.main, "at":format!("talk {id}"), "n":n, "seen":one.key()}),
                );
            }
            // It waits here already.
            notice::Act::Goes => return None,
        };
        let (n, one) = buttons(card).enumerate().find(|(_, one)| one.does == *does)?;
        let mut all = self.button(d, card, n, one);
        (all["words"], all["main"], all["note"]) = (it.words.clone().into(), it.main.into(), "".into());
        Some(all)
    }

    fn button(&self, d: &Desk, card: &Card, n: usize, it: &Button) -> Value {
        let ticked = if let Press::Tick(ask, n) = it.does { Some(self.through.ticks(ask).contains(&n)) } else { None };
        // The words that stand there when one begins to write, and what the button under them is called.
        let begins = match it.does {
            Press::Write(id) => Some((self.through.words(d, id), d.decision(id).map(sends).unwrap_or_default())),
            Press::Own(..) => Some((String::new(), "Answer".into())),
            _ => None,
        };
        // The quiet ones have one row together, in the width of a hand.
        let words = if matches!(it.does, Press::Own(..)) { "Write an answer" } else { &it.words };
        json!({"n":n, "words":words, "note":it.note, "main":it.main, "quiet":n >= card.answers.len(), "ticked":ticked,
            "final":final_one(d, &it.does), "url":leads(d, &it.does), "elsewhere":elsewhere(d, &it.does), "writes":begins})
    }

    fn whole(&self, d: &Desk, card: &Card) -> Value {
        let bright = card.bright.clone().unwrap_or(0..0);
        let shows = match &card.shows {
            Shows::Nothing => Value::Null,
            Shows::Command(all) => json!({"command":all}),
            Shows::Words(all) => json!({"words":all, "by":words::TYPED_BEFORE_IT_WENT}),
            Shows::Letter { whole, answer } => json!({"words":whole, "answer":answer}),
            Shows::Many(all) => {
                let all = all.iter().filter_map(|id| d.decision(*id));
                json!({"many":all.map(|it| (&it.from, &it.title, leads(d, &Press::Look(it.id)))).collect::<Vec<_>>()})
            }
        };
        json!({"from":card.from, "then":card.made, "title":card.title, "tall":card.tall || card.many, "shows":shows, "speaks":card.speaks.iter().chain(card.checked.iter().map(|it| &it.1)).collect::<Vec<_>>(),
            "why":[&card.reason[..bright.start], &card.reason[bright.clone()], &card.reason[bright.end..]],
            "lines":card.lines, "came":card.came, "busy":card.busy,
            "buttons":buttons(card).enumerate().map(|(n, it)| self.button(d, card, n, it)).collect::<Vec<_>>()})
    }
}

/// The notice as it is everywhere. The page only draws it.
fn said(d: &Desk, it: &Notice, answers: Vec<Value>) -> Value {
    let sign = match it.sign {
        Sign::Stopped => "stopped",
        Sign::Limit => "limit",
        Sign::New => "fresh",
        _ => "asks",
    };
    let more = if it.more.is_empty() { &it.note } else { &it.more };
    json!({"sign":sign, "who":it.who, "place":it.place, "then":it.at, "what":it.what, "more":more,
        "runs":it.runs, "answers":answers})
}

/// What came to an end today: what, what came of it, and when.
fn over(d: &Desk, at: Ms, it: Done) -> Option<Value> {
    let time = d.at_the_wall(at);
    Some(match it {
        Done::Thing(id) => {
            let it = d.entry(id)?;
            json!({"at":id, "thread":id, "title":it.name, "about":it.line, "time":time})
        }
        Done::Decision(id) => {
            let card = d.card(Need::Decision(id), None)?;
            json!({"at":id, "title":card.what, "about":d.decided(id), "time":time, "url":leads(d, &Press::Look(id))})
        }
    })
}
