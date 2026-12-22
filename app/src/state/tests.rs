use nova_model::*;

use super::*;

fn session(id: &str, project: &str, status: Status) -> Session {
    Session { id: id.into(), project: project.into(), title: format!("The {id}"), status, ..Session::default() }
}

/// Two spaces, three projects, five sessions, two models.
fn state() -> State {
    let mut s = State::default();
    let space = |id: &str| Space { id: id.into(), name: id.to_uppercase() };
    let project =
        |id: &str, space: &str| Project { id: id.into(), space: space.into(), name: id.into(), ..Project::default() };
    let model = |provider: &str, id: &str| Model {
        provider: provider.into(),
        id: id.into(),
        name: id.to_uppercase(),
        ..Model::default()
    };
    s.apply(Event::Spaces(vec![space("work"), space("home")]));
    s.apply(Event::Projects(vec![project("shop", "work"), project("site", "work"), project("food", "home")]));
    s.apply(Event::Sessions(vec![
        session("cart", "shop", Status::Working),
        session("photos", "shop", Status::Asks),
        session("page", "site", Status::Done),
        Session { settled: true, ..session("old", "site", Status::Done) },
        session("menu", "food", Status::Done),
    ]));
    let pick = Some(Pick { provider: "claude".into(), model: "opus".into(), effort: None });
    s.apply(Event::Models { list: vec![model("claude", "opus"), model("codex", "astra")], pick });
    s
}

fn shows(s: &State) -> Vec<&Show> {
    s.panes().iter().map(|p| &p.show).collect()
}

fn key(s: &State, i: usize) -> u64 {
    s.panes()[i].key
}

fn write(s: &mut State, i: usize, text: &str) {
    let pane = key(s, i);
    s.on(Input::Typed { pane, text: text.into() });
}

fn send(s: &mut State, i: usize, text: &str) -> Vec<Act> {
    write(s, i, text);
    s.on(Input::Send(key(s, i)))
}

fn you(text: &str) -> Block {
    Block::You { text: text.into(), queued: false }
}

fn ended() -> Block {
    Block::Ended { took_ms: 1000, status: Status::Done }
}

fn labels(s: &State) -> Vec<String> {
    s.hits().into_iter().map(|h| h.label).collect()
}

#[test]
fn it_starts_with_one_empty_page_and_the_first_space() {
    let s = state();
    assert_eq!(s.space, "work");
    assert_eq!((s.desk().tabs.len(), shows(&s)), (1, vec![&Show::NEW]));
    assert_eq!(s.listed(false).map(|s| s.id.as_str()).collect::<Vec<_>>(), ["cart", "photos", "page"]);
    assert_eq!(s.listed(true).map(|s| s.id.as_str()).collect::<Vec<_>>(), ["old"]);
}

#[test]
fn going_to_a_session_fills_the_page_and_watches_it() {
    let mut s = state();
    assert_eq!(s.on(Input::Go("cart".into())), [Act::Watch { session: "cart".into(), on: true }]);
    assert_eq!(shows(&s), [&Show::Session("cart".into())]);
    let acts = s.on(Input::Go("page".into()));
    assert!(acts.contains(&Act::Watch { session: "cart".into(), on: false }));
    assert!(acts.contains(&Act::Watch { session: "page".into(), on: true }));
}

#[test]
fn going_to_a_session_that_has_a_tab_goes_to_that_tab() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::OpenTab("page".into()));
    s.on(Input::Go("cart".into()));
    assert_eq!((s.desk().tabs.len(), s.desk().cur, s.went), (2, 0, -1));
}

#[test]
fn a_session_from_another_space_brings_its_space() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Go("menu".into()));
    assert_eq!((s.space.as_str(), shows(&s)), ("home", vec![&Show::Session("menu".into())]));
    s.on(Input::Space("work".into()));
    assert_eq!(shows(&s), [&Show::Session("cart".into())], "a space keeps its tabs");
}

#[test]
fn closing_a_tab_keeps_the_one_shown_and_the_last_one_stays() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::OpenTab("photos".into()));
    s.on(Input::OpenTab("page".into()));
    s.on(Input::Shut(0));
    assert_eq!(shows(&s), [&Show::Session("page".into())]);
    s.on(Input::Shut(1));
    assert_eq!(shows(&s), [&Show::Session("photos".into())]);
    s.on(Input::Shut(0));
    assert_eq!(s.desk().tabs.len(), 1);
}

#[test]
fn a_tab_holds_up_to_two_things_beside_the_main_one() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Side(Tool::Changes));
    s.on(Input::Side(Tool::Terminal));
    s.on(Input::Side(Tool::Changes));
    let tool = |tool| Show::Tool { tool, session: Some("cart".into()) };
    assert_eq!(shows(&s), [&Show::Session("cart".into()), &tool(Tool::Changes), &tool(Tool::Terminal)]);
    s.on(Input::Side(Tool::Plan));
    assert_eq!(shows(&s)[2], &tool(Tool::Plan), "a fourth takes the last place");
    assert!(!s.slim);
}

#[test]
fn an_empty_page_beside_is_filled_first() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Beside);
    s.on(Input::Side(Tool::Plan));
    assert_eq!(s.panes().len(), 2);
    s.on(Input::Beside);
    assert_eq!(s.panes().len(), 1, "the same button closes what is beside");
}

#[test]
fn a_narrow_window_gives_the_left_side_away_and_takes_it_back() {
    let mut s = state();
    s.on(Input::Width(728.0));
    s.on(Input::Go("cart".into()));
    s.on(Input::Side(Tool::Changes));
    assert!(s.slim);
    s.on(Input::Side(Tool::Terminal));
    assert_eq!(s.panes().len(), 2, "there is room for one");
    s.on(Input::Close(key(&s, 1)));
    assert!(!s.slim);
    s.on(Input::Slim);
    s.on(Input::Side(Tool::Changes));
    s.on(Input::Beside);
    assert!(s.slim, "who hid it by hand keeps it hidden");
}

#[test]
fn a_pane_becomes_a_tab_of_its_own() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Agent { session: "cart".into(), id: "a1".into() });
    s.on(Input::ToTab(key(&s, 1)));
    assert_eq!((s.desk().tabs.len(), s.desk().cur), (2, 1));
    assert_eq!(shows(&s), [&Show::Agent { session: "cart".into(), id: "a1".into() }]);
    assert_eq!(s.desk().tabs[0].len(), 1);
}

#[test]
fn an_agent_beside_is_watched_with_its_session() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    let acts = s.on(Input::Agent { session: "cart".into(), id: "a1".into() });
    assert_eq!(acts, [Act::Watch { session: "a1".into(), on: true }]);
}

#[test]
fn changes_and_files_are_asked_for_when_they_come_on_screen() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    assert_eq!(s.on(Input::Side(Tool::Changes)), [Act::Diffs { session: "cart".into() }]);
    assert_eq!(s.on(Input::Side(Tool::Files)), [Act::Files { session: "cart".into(), folder: String::new() }]);
    assert_eq!(s.on(Input::Slim), []);
    let more = Session {
        changes: Some(Changes { files: 1, added: 2, removed: 0 }),
        ..session("cart", "shop", Status::Working)
    };
    assert_eq!(s.apply(Event::Session(more)), [Act::Diffs { session: "cart".into() }], "more changed");
}

#[test]
fn a_folder_opens_once_and_closes_without_asking() {
    let mut s = state();
    let input = Input::Folder { session: "cart".into(), folder: "src".into() };
    assert_eq!(s.on(input.clone()), [Act::Files { session: "cart".into(), folder: "src".into() }]);
    assert!(s.open_folders.contains(&("cart".into(), "src".into())));
    assert_eq!(s.on(input), []);
    assert!(s.open_folders.is_empty());
}

#[test]
fn a_message_goes_out_and_the_box_is_empty_again() {
    let mut s = state();
    s.on(Input::Go("page".into()));
    assert_eq!(
        send(&mut s, 0, "  Now the footer "),
        [Act::Send { session: "page".into(), text: "Now the footer".into() }]
    );
    assert_eq!(s.draft(&Show::Session("page".into())), "");
    assert_eq!(send(&mut s, 0, "   "), []);
}

#[test]
fn unsent_words_wait_in_their_own_box() {
    let mut s = state();
    s.on(Input::Go("page".into()));
    write(&mut s, 0, "half a thought");
    s.on(Input::Go("cart".into()));
    assert_eq!(s.draft(&s.panes()[0].show), "");
    s.on(Input::Go("page".into()));
    assert_eq!(s.draft(&s.panes()[0].show), "half a thought");
}

#[test]
fn an_empty_box_stops_a_running_turn_and_words_in_it_send() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    assert!(s.stops(&s.panes()[0].show));
    assert_eq!(s.on(Input::Send(key(&s, 0))), [Act::Stop { session: "cart".into() }]);
    write(&mut s, 0, "Also Norway");
    assert!(!s.stops(&s.panes()[0].show));
}

#[test]
fn a_new_session_takes_the_page_it_was_asked_from() {
    let mut s = state();
    s.on(Input::Go("page".into()));
    s.on(Input::NewTab(None));
    let acts = send(&mut s, 0, "Tidy the readme");
    assert!(
        matches!(&acts[..], [Act::Start { project, text, how: How::Chat, .. }] if project == "site" && text == "Tidy the readme")
    );
    assert_eq!(shows(&s), [&Show::Starting { text: "Tidy the readme".into() }]);
    let acts = s.apply(Event::Session(session("new", "site", Status::Working)));
    assert_eq!(shows(&s), [&Show::Session("new".into())]);
    assert_eq!(acts, [Act::Watch { session: "new".into(), on: true }]);
}

#[test]
fn a_session_started_elsewhere_takes_nobodys_page() {
    let mut s = state();
    s.apply(Event::Session(session("other", "shop", Status::Working)));
    assert_eq!(shows(&s), [&Show::NEW]);
    assert!(s.session("other").is_some());
}

#[test]
fn a_start_that_failed_gives_the_words_back() {
    let mut s = state();
    send(&mut s, 0, "Tidy the readme");
    s.apply(Event::Failed { why: "No such folder".into() });
    assert_eq!(shows(&s), [&Show::NEW]);
    assert_eq!(s.draft(&Show::NEW), "Tidy the readme");
    assert_eq!(s.failed.as_deref(), Some("No such folder"));
    s.on(Input::Escape);
    assert_eq!(s.failed, None);
}

#[test]
fn a_background_start_closes_its_page() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::NewTab(Some("shop".into())));
    s.on(Input::How(How::Background));
    let acts = send(&mut s, 0, "Check links");
    assert!(acts.iter().any(|a| matches!(a, Act::Start { project, how: How::Background, .. } if project == "shop")));
    assert_eq!(shows(&s), [&Show::Session("cart".into())]);
}

#[test]
fn without_a_project_a_start_says_what_is_missing() {
    let mut s = State::default();
    assert_eq!(send(&mut s, 0, "Hello"), []);
    assert!(s.failed.is_some());
    assert_eq!(s.draft(&Show::NEW), "Hello");
}

#[test]
fn the_question_card_shows_this_space_only_and_goes_once_answered() {
    let mut s = state();
    let ask =
        |id: &str, session: &str| Ask { id: id.into(), session: session.into(), free_text: true, ..Ask::default() };
    s.apply(Event::Asks(vec![ask("q0", "menu"), ask("q1", "photos")]));
    assert_eq!(s.ask().map(|a| a.id.as_str()), Some("q1"));
    let acts = s.on(Input::Answer { ask: "q1".into(), text: "Keep".into() });
    assert_eq!(acts, [Act::Answer { ask: "q1".into(), session: "photos".into(), text: "Keep".into() }]);
    assert_eq!(s.ask(), None);
    assert_eq!(s.on(Input::Answer { ask: "q1".into(), text: "Keep".into() }), [], "one question, one answer");
}

#[test]
fn words_typed_in_a_session_that_asks_are_the_answer() {
    let mut s = state();
    let ask = Ask { id: "q1".into(), session: "photos".into(), free_text: true, ..Ask::default() };
    s.apply(Event::Asks(vec![ask]));
    s.on(Input::Go("photos".into()));
    let acts = send(&mut s, 0, "Only the last ten");
    assert_eq!(acts, [Act::Answer { ask: "q1".into(), session: "photos".into(), text: "Only the last ten".into() }]);
}

#[test]
fn text_joins_the_block_it_belongs_to_and_only_that_one_is_redrawn() {
    let mut s = state();
    let say = Block::Say { text: "Tax".into(), done: false };
    s.apply(Event::Chat { session: "cart".into(), at: 0, blocks: vec![you("Fix it"), say] });
    let before = s.talk("cart").map(|t| t.stamps.clone()).unwrap_or_default();
    s.dirty = Dirty::default();
    s.apply(Event::Text { session: "cart".into(), at: 1, more: " was".into() });
    let talk = s.talk("cart").unwrap();
    assert_eq!(talk.blocks[1], Block::Say { text: "Tax was".into(), done: false });
    assert_eq!(talk.stamps[0], before[0]);
    assert!(talk.stamps[1] > before[1]);
    assert_eq!(s.dirty, Dirty::PANES);
    s.apply(Event::Text { session: "cart".into(), at: 9, more: "lost".into() });
}

#[test]
fn a_chat_is_replaced_from_an_index_on() {
    let mut s = state();
    s.apply(Event::Chat { session: "cart".into(), at: 0, blocks: vec![you("One"), you("Two"), you("Three")] });
    let kept = s.talk("cart").unwrap().stamps[1];
    s.apply(Event::Chat { session: "cart".into(), at: 1, blocks: vec![you("Two")] });
    let talk = s.talk("cart").unwrap();
    assert_eq!((talk.blocks.len(), talk.stamps.len()), (2, 2));
    assert_eq!(talk.stamps[1], kept, "the same block is not drawn again");
}

#[test]
fn a_turn_that_ends_moves_and_then_rests_but_an_old_chat_does_not() {
    let mut s = state();
    let chat = |at, blocks| Event::Chat { session: "cart".into(), at, blocks };
    s.apply(chat(0, vec![you("One"), ended()]));
    assert!(s.moving.is_empty(), "a chat that loads is simply there");
    s.apply(chat(2, vec![you("Two")]));
    s.apply(chat(3, vec![ended()]));
    assert!(s.moving.contains(&("cart".into(), 2)) && s.moving.contains(&("cart".into(), 3)));
    s.on(Input::Rest);
    assert!(s.moving.is_empty());
}

#[test]
fn folding_a_turn_moves_it_and_folding_a_thought_does_not() {
    let mut s = state();
    let work = Block::Work { title: "Read".into(), text: "Hm".into(), calls: vec![], done: true };
    s.apply(Event::Chat { session: "cart".into(), at: 0, blocks: vec![work, ended()] });
    s.on(Input::Fold { session: "cart".into(), at: 0 });
    assert!(s.is_unfolded("cart", 0) && s.moving.is_empty());
    s.on(Input::Fold { session: "cart".into(), at: 1 });
    assert!(s.is_unfolded("cart", 1) && !s.moving.is_empty());
    s.on(Input::Fold { session: "cart".into(), at: 1 });
    assert!(!s.is_unfolded("cart", 1));
}

#[test]
fn the_plan_and_agents_share_one_drawer() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    let pane = key(&s, 0);
    s.on(Input::Drawer { pane, drawer: Drawer::Plan });
    s.on(Input::Drawer { pane, drawer: Drawer::Agents });
    assert_eq!(s.drawer, Some((pane, Drawer::Agents)));
    s.on(Input::Drawer { pane, drawer: Drawer::Agents });
    assert_eq!(s.drawer, None);
    s.on(Input::Drawer { pane, drawer: Drawer::Plan });
    s.on(Input::Escape);
    assert_eq!(s.drawer, None);
}

#[test]
fn progress_names_the_step_being_worked_on() {
    let mut s = state();
    assert_eq!(s.progress("cart"), None);
    let steps = vec![("Look".into(), Step::Done), ("Fix".into(), Step::Now), ("Check".into(), Step::Todo)];
    s.apply(Event::Plan { session: "cart".into(), phases: vec![Phase { name: "All".into(), steps }] });
    assert_eq!(s.progress("cart"), Some(("Fix", 1, 3)));
}

#[test]
fn escape_closes_what_floats_before_the_drawer() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    let pane = key(&s, 0);
    s.on(Input::Drawer { pane, drawer: Drawer::Plan });
    s.on(Input::Find(None));
    s.on(Input::Escape);
    assert!(s.float.is_none() && s.drawer.is_some());
}

#[test]
fn the_search_finds_sessions_then_tools_and_takes_the_lit_row() {
    let mut s = state();
    s.on(Input::Find(None));
    assert_eq!(labels(&s)[..4], ["The cart", "The photos", "The page", "Browser"], "this space, nothing settled");
    s.on(Input::Query("OLD".into()));
    assert_eq!(s.hits()[0].note, "Settled");
    s.on(Input::Query("the".into()));
    s.on(Input::Move(-1));
    assert!(matches!(s.float, Some(Float::Find { at: 4, .. })), "up from the first is the last");
    s.on(Input::Take);
    assert_eq!((s.space.as_str(), &s.float), ("home", &None));
    s.on(Input::Find(None));
    s.on(Input::Query("nothing like it".into()));
    assert_eq!(s.on(Input::Take), []);
}

#[test]
fn a_session_can_be_named_in_a_message() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    write(&mut s, 0, "Like ");
    let pane = key(&s, 0);
    s.on(Input::Menu { menu: Menu::Add, pane });
    s.on(Input::Move(2));
    s.on(Input::Take);
    assert_eq!(labels(&s), ["The cart", "The photos", "The page"]);
    s.on(Input::Move(2));
    s.on(Input::Take);
    assert_eq!(s.draft(&s.panes()[0].show), "Like @The page ");
    assert_eq!(s.float, None);
}

#[test]
fn a_menu_opens_on_the_row_in_use_and_the_same_button_closes_it() {
    let mut s = state();
    let menu = Input::Menu { menu: Menu::Space, pane: 0 };
    s.on(Input::Space("home".into()));
    s.on(menu.clone());
    assert!(matches!(s.float, Some(Float::Menu { at: 1, .. })));
    s.on(menu);
    assert_eq!(s.float, None);
}

#[test]
fn a_model_is_chosen_for_one_session_or_for_the_next() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Menu { menu: Menu::Model, pane: key(&s, 0) });
    s.on(Input::Move(1));
    let pick = Pick { provider: "codex".into(), model: "astra".into(), effort: None };
    assert_eq!(s.on(Input::Take), [Act::Choose { session: Some("cart".into()), pick }]);
    assert_eq!((s.model_name(Some("cart")), s.model_name(None)), ("ASTRA", "OPUS"));
}

#[test]
fn an_engine_brings_a_model_it_can_run() {
    let mut s = state();
    let acts = s.on(Input::Engine(Some("codex".into())));
    assert!(matches!(&acts[..], [Act::Choose { session: None, pick }] if pick.model == "astra"));
    assert_eq!(s.models_for(None).count(), 1);
    assert_eq!(s.models_for(Some("cart")).count(), 2);
    assert_eq!(s.on(Input::Engine(None)), []);
}

#[test]
fn the_switcher_moves_while_held_and_goes_when_let_go() {
    let mut s = state();
    s.on(Input::Switch(1));
    assert_eq!(s.float, None, "one tab has nowhere to go");
    s.on(Input::OpenTab("cart".into()));
    s.on(Input::OpenTab("page".into()));
    s.on(Input::Switch(1));
    s.on(Input::Switch(1));
    assert_eq!((&s.float, s.desk().cur), (&Some(Float::Switch(1)), 2));
    s.on(Input::Release);
    assert_eq!((&s.float, s.desk().cur), (&None, 1));
}

#[test]
fn sessions_that_are_gone_leave_no_pane_behind() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Side(Tool::Changes));
    s.on(Input::OpenTab("page".into()));
    s.apply(Event::Gone("cart".into()));
    assert_eq!((s.desk().tabs.len(), shows(&s)), (1, vec![&Show::Session("page".into())]));
    s.apply(Event::Gone("page".into()));
    assert_eq!(shows(&s), [&Show::NEW]);
}

#[test]
fn settling_is_asked_and_shown_once_the_engine_agrees() {
    let mut s = state();
    assert_eq!(
        s.on(Input::Settle { session: "page".into(), on: true }),
        [Act::Settle { session: "page".into(), on: true }]
    );
    assert_eq!(s.listed(true).count(), 1);
    s.apply(Event::Session(Session { settled: true, ..session("page", "site", Status::Done) }));
    assert_eq!(s.listed(true).count(), 2);
}

#[test]
fn recent_sessions_are_the_newest_without_a_tab() {
    let mut s = state();
    s.apply(Event::Session(Session { last_at_ms: 9, ..session("page", "site", Status::Done) }));
    s.on(Input::Go("cart".into()));
    assert_eq!(s.recent().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["page", "photos"]);
}

#[test]
fn a_gap_drags_only_so_far() {
    let mut s = state();
    s.on(Input::Split { x: Some(0.9), y: None });
    assert_eq!(s.split, (0.75, 0.58));
    s.on(Input::Split { x: None, y: Some(0.1) });
    assert_eq!(s.split, (0.75, 0.25));
}
