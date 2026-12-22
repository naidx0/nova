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
    s.on(Input::Side(Tool::Files));
    s.on(Input::Side(Tool::Changes));
    let tool = |tool| Show::Tool { tool, session: Some("cart".into()) };
    assert_eq!(shows(&s), [&Show::Session("cart".into()), &tool(Tool::Changes), &tool(Tool::Files)]);
    s.on(Input::Side(Tool::Plan));
    assert_eq!(shows(&s)[2], &tool(Tool::Plan), "a fourth takes the last place");
    assert!(!s.slim);
}

/// The shells beside the main pane, top to bottom.
fn shells(s: &State) -> Vec<Id> {
    s.panes().iter().filter_map(|p| p.show.shell().cloned()).collect()
}

fn sized(s: &mut State, id: &Id) -> Vec<Act> {
    s.on(Input::ShellSize { id: id.clone(), cols: 80, rows: 24 })
}

#[test]
fn a_shell_opens_in_its_sessions_folder_once_its_size_is_known() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    assert_eq!(s.on(Input::Side(Tool::Terminal)), []);
    let id = shells(&s)[0].clone();
    assert_eq!(sized(&mut s, &id), [Act::TermOpen { id: id.clone(), session: "cart".into(), cols: 80, rows: 24 }]);
    let more = Input::ShellSize { id: id.clone(), cols: 90, rows: 24 };
    assert_eq!(s.on(more), [Act::TermSize { id: id.clone(), cols: 90, rows: 24 }]);
    s.on(Input::Go("page".into()));
    assert_eq!(shells(&s), [id.clone()], "another session in the main pane leaves it alone");
    assert_eq!(s.on(Input::Close(key(&s, 1))).last(), Some(&Act::TermClose { id }));
}

#[test]
fn every_terminal_is_another_shell_and_none_is_pushed_out() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Side(Tool::Terminal));
    s.on(Input::Side(Tool::Terminal));
    let two = shells(&s);
    assert_eq!(two.len(), 2);
    assert_ne!(two[0], two[1]);
    for id in &two {
        sized(&mut s, id);
    }
    // No room is left, so what comes next is a tab of its own.
    let acts = s.on(Input::Side(Tool::Changes));
    assert!(!acts.iter().any(|a| matches!(a, Act::TermClose { .. })), "{acts:?}");
    assert_eq!((s.desk().tabs.len(), s.desk().cur), (2, 1));
    s.on(Input::Tab(0));
    assert_eq!(shells(&s), two);
    s.on(Input::Close(key(&s, 1)));
    s.on(Input::Side(Tool::Changes));
    s.on(Input::Side(Tool::Plan));
    assert_eq!(shells(&s), two[1..], "a tool gives way to a tool");
}

#[test]
fn shells_go_on_while_the_side_is_hidden() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Side(Tool::Terminal));
    s.on(Input::Side(Tool::Changes));
    let id = shells(&s)[0].clone();
    sized(&mut s, &id);
    assert_eq!(s.on(Input::Beside), [], "nothing is closed");
    assert_eq!(s.panes().len(), 1);
    s.on(Input::Go("page".into()));
    s.on(Input::Beside);
    assert_eq!((s.panes().len(), shells(&s)), (2, vec![id.clone()]), "the same shell comes back");
    s.on(Input::Beside);
    s.on(Input::OpenTab("photos".into()));
    assert_eq!(s.on(Input::Shut(0)).last(), Some(&Act::TermClose { id }), "it ends with its tab");
}

#[test]
fn a_session_opened_from_a_tab_that_is_a_shell_gets_its_own() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Side(Tool::Terminal));
    s.on(Input::ToTab(key(&s, 1)));
    let id = shells(&s)[0].clone();
    sized(&mut s, &id);
    let acts = s.on(Input::Go("page".into()));
    assert!(!acts.contains(&Act::TermClose { id }), "{acts:?}");
    assert_eq!((s.desk().tabs.len(), shows(&s)), (3, vec![&Show::Session("page".into())]));
}

#[test]
fn a_shell_that_ended_stays_to_be_read_and_another_takes_its_place() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Side(Tool::Terminal));
    let id = shells(&s)[0].clone();
    sized(&mut s, &id);
    s.apply(Event::TermEnded { id: id.clone() });
    assert!(s.shells[&id].ended && shells(&s) == [id.clone()]);
    assert_eq!(sized(&mut s, &id), [], "nothing is asked of a shell that is gone");
    assert_eq!(s.on(Input::ShellAgain(id.clone())), [], "and it needs no closing");
    let next = shells(&s)[0].clone();
    assert_ne!(next, id);
    assert!(matches!(&sized(&mut s, &next)[..], [Act::TermOpen { session, .. }] if session == "cart"));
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
    s.on(Input::Side(Tool::Files));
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
        changes: Some(Changes { files: Some(1), added: 2, removed: 0 }),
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
    // The engine says which session the wish became; one that only happens to appear is someone else's.
    s.apply(Event::Session(session("other", "site", Status::Working)));
    assert!(matches!(shows(&s)[0], Show::Starting { .. }));
    let acts = s.apply(Event::Started { session: "new".into(), how: How::Chat });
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
    s.apply(Event::Failed { session: None, why: "No such folder".into(), unsent: None });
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
    assert!(s.ask().is_some());
    s.on(Input::Go("photos".into()));
    assert_eq!(s.ask(), None, "one question shows in one place");
    s.on(Input::Go("cart".into()));
    assert!(s.ask().is_some());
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
    assert_eq!(s.dirty, Dirty { panes: true, ..Dirty::default() });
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
    // Lit by the tab itself, not by its place, which can change while it is lit.
    let lit = s.desk().tabs[1][0].key;
    assert_eq!((&s.float, s.desk().cur), (&Some(Float::Switch(lit)), 2));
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

fn call(target: &str, took_ms: Option<u64>) -> Call {
    Call { kind: Kind::Read, target: target.into(), took_ms, at_ms: 5000, ..Call::default() }
}

/// Block 1 of the chat "cart": a thought that is under way, with these calls.
fn thinks(s: &mut State, calls: Vec<Call>) {
    let work = Block::Work { title: String::new(), text: "Hm".into(), calls, done: false };
    s.apply(Event::Chat { session: "cart".into(), at: 0, blocks: vec![you("Fix it"), work] });
}

#[test]
fn the_line_above_the_box_names_the_call_being_made() {
    let mut s = state();
    thinks(&mut s, vec![]);
    assert_eq!(s.doing("cart"), "Thinking");
    thinks(&mut s, vec![call("a.rs", Some(4)), call("b.rs", None)]);
    assert_eq!(s.doing("cart"), "Reading b.rs");
    thinks(&mut s, vec![call("a.rs", Some(4)), call("b.rs", Some(9))]);
    assert_eq!(s.doing("cart"), "Thinking");
    let changes = Some(Changes { files: Some(1), added: 2, removed: 0 });
    s.apply(Event::Session(Session { changes, ..session("cart", "shop", Status::Done) }));
    assert_eq!(s.doing("cart"), "Done, 1 file changed");
}

#[test]
fn the_trace_holds_this_turn_only() {
    let mut s = state();
    thinks(&mut s, vec![call("a.rs", Some(4))]);
    assert_eq!(s.trace("cart").len(), 1);
    s.apply(Event::Chat { session: "cart".into(), at: 2, blocks: vec![ended(), you("And now?")] });
    assert_eq!(s.trace("cart").len(), 0);
}

#[test]
fn trace_times_count_from_the_start_of_the_turn_and_only_go_up() {
    let mut s = state();
    s.now_ms = 4000;
    s.apply(Event::Session(session("cart", "shop", Status::Done)));
    s.apply(Event::Session(session("cart", "shop", Status::Working)));
    let at = |at_ms| Call { at_ms, ..call("a.rs", Some(4)) };
    thinks(&mut s, vec![at(5000), at(9000), at(7000), at(12_000)]);
    let times: Vec<u64> = s.trace("cart").iter().map(|c| c.0).collect();
    assert_eq!(times, [1000, 5000, 5000, 8000]);
}

fn pace(s: &mut State, kind: Kind, amount: u32) {
    s.apply(Event::Pace { session: "cart".into(), kind, amount });
}

#[test]
fn only_another_kind_of_work_draws_more_than_the_graph() {
    let mut s = state();
    pace(&mut s, Kind::Read, 40);
    s.dirty = Dirty::default();
    pace(&mut s, Kind::Read, 40);
    assert_eq!(s.dirty, Dirty::default());
    pace(&mut s, Kind::Run, 1);
    assert!(s.dirty.left && s.dirty.top);
    assert_eq!(s.kind("cart"), Kind::Run);
}

#[test]
fn the_graph_goes_flat_when_nothing_comes_back_and_then_rests() {
    let mut s = state();
    assert!(!s.beat());
    s.on(Input::Go("cart".into()));
    pace(&mut s, Kind::Read, 5000);
    assert!(s.beat());
    assert_eq!(s.talk("cart").unwrap().pace, [(Kind::Read, 1.0)]);
    assert!((0..FLAT).all(|_| s.beat()));
    assert!(!s.beat(), "a flat graph has nothing more to show");
    pace(&mut s, Kind::Read, 9);
    assert!(s.beat());
    s.apply(Event::Session(session("cart", "shop", Status::Done)));
    pace(&mut s, Kind::Read, 9);
    assert!(!s.beat(), "a session at rest costs nothing");
}

#[test]
fn a_command_that_says_nothing_keeps_the_lowest_row_lit() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    let run = |took_ms| Call { kind: Kind::Run, ..call("cargo test", took_ms) };
    thinks(&mut s, vec![run(None)]);
    assert_eq!(s.kind("cart"), Kind::Run, "no output is needed to know what runs");
    assert!((0..FLAT).all(|_| s.beat()));
    assert!(!s.beat(), "a graph that does not change costs nothing");
    assert!(s.talk("cart").unwrap().pace.iter().all(|p| *p == (Kind::Run, QUIET)));
    thinks(&mut s, vec![run(Some(900))]);
    assert!((0..FLAT).all(|_| s.beat()), "then it goes dark");
    assert!(s.talk("cart").unwrap().pace.ends_with(&[(Kind::Think, 0.0); FLAT]));
    assert!(!s.beat());
}

#[test]
fn a_session_is_heard_in_every_tab_until_its_last_pane_closes() {
    let mut s = state();
    let told = |acts: Vec<Act>| -> Vec<(String, bool)> {
        let watch = |a| if let Act::Watch { session, on } = a { Some((session, on)) } else { None };
        acts.into_iter().filter_map(watch).collect()
    };
    s.on(Input::Go("cart".into()));
    assert_eq!(told(s.on(Input::OpenTab("page".into()))), [("page".into(), true)]);
    assert_eq!(told(s.on(Input::Drop { held: Held::Session("cart".into()), land: Land::In(1) })), []);
    assert_eq!(told(s.on(Input::Tab(0))), []);
    assert_eq!(told(s.on(Input::Shut(0))), [], "it still shows beside the other");
    assert_eq!(told(s.on(Input::Close(key(&s, 1)))), [("cart".into(), false)]);
}

#[test]
fn a_lost_engine_is_named_until_it_is_back() {
    let mut s = state();
    let lost = |retry_in_ms| Event::Link(Link::Lost { why: "The engine stopped.".into(), retry_in_ms });
    s.apply(lost(500));
    assert_eq!(s.lost().as_deref(), Some("The engine stopped. Trying again."));
    s.apply(lost(0));
    assert_eq!(s.lost().as_deref(), Some("The engine stopped."), "nothing is tried that is not");
    s.apply(Event::Link(Link::Ready));
    assert_eq!(s.lost(), None);
}

#[test]
fn the_files_are_counted_when_a_turn_that_edited_ends() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    let mut turn = |blocks| {
        s.apply(Event::Session(session("cart", "shop", Status::Working)));
        s.apply(Event::Chat { session: "cart".into(), at: 0, blocks });
        s.apply(Event::Session(session("cart", "shop", Status::Done)))
    };
    let edit = || Block::Diff(FileDiff { path: "a.rs".into(), ..Default::default() });
    assert_eq!(turn(vec![you("Fix it"), edit()]), [Act::Diffs { session: "cart".into() }]);
    assert_eq!(turn(vec![you("Fix it"), edit(), you("Why?")]), [], "the last turn edited nothing");

    let one = Some(Changes { files: Some(1), added: 0, removed: 0 });
    s.apply(Event::Session(Session { changes: one, ..session("cart", "shop", Status::Done) }));
    let files = vec![FileDiff { path: "a.rs".into(), added: 2, removed: 1, lines: Vec::new() }];
    s.apply(Event::Diffs { session: "cart".into(), files });
    assert_eq!(s.doing("cart"), "Done, 1 file changed");
    assert_eq!(s.changes("cart"), Some(Changes { files: Some(1), added: 2, removed: 1 }), "summed from its files");
}

#[test]
fn a_question_does_not_start_the_turn_again() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    for (status, now_ms) in
        [(Status::Done, 0), (Status::Working, 1_000), (Status::Asks, 8_000), (Status::Working, 9_000)]
    {
        s.now_ms = now_ms;
        s.apply(Event::Session(session("cart", "shop", status)));
        if now_ms == 1_000 {
            pace(&mut s, Kind::Read, 30);
            s.beat();
        }
    }
    assert_eq!(s.began("cart"), Some(1_000));
    assert!(!s.talk("cart").unwrap().pace.is_empty(), "what came back before the question stays drawn");
    s.apply(Event::Sessions(vec![session("cart", "shop", Status::Asks)]));
    s.apply(Event::Sessions(vec![session("cart", "shop", Status::Working)]));
    assert_eq!(s.began("cart"), Some(1_000), "also when the whole list comes again");
}

#[test]
fn a_long_turn_keeps_a_bounded_pace_and_a_new_one_starts_flat() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    for _ in 0..5000 {
        pace(&mut s, Kind::Read, 30);
        s.beat();
    }
    assert!((MOST_PACE / 2..=MOST_PACE).contains(&s.talk("cart").unwrap().pace.len()));
    s.apply(Event::Session(session("cart", "shop", Status::Done)));
    s.apply(Event::Session(session("cart", "shop", Status::Working)));
    assert!(s.talk("cart").unwrap().pace.is_empty());
}

#[test]
fn a_turn_counts_up_and_then_says_how_long_it_took() {
    let mut s = state();
    s.now_ms = 1000;
    s.apply(Event::Session(session("page", "site", Status::Working)));
    s.now_ms = 9000;
    assert_eq!(s.turn_time("page"), Some(8));
    s.apply(Event::Chat { session: "page".into(), at: 0, blocks: vec![you("Hi"), ended()] });
    s.apply(Event::Session(session("page", "site", Status::Done)));
    assert_eq!(s.turn_time("page"), Some(1));
}

#[test]
fn several_answers_go_out_one_to_a_line() {
    let mut s = state();
    for word in ["Mugs", "Cards", "Mugs", "Posters"] {
        s.on(Input::PickAnswer(word.into()));
    }
    assert_eq!(s.picked, ["Cards", "Posters"]);
    s.on(Input::Answer { ask: "none".into(), text: String::new() });
    assert!(s.picked.is_empty());
}

#[test]
fn a_new_session_stays_on_screen_until_its_row_comes() {
    let mut s = state();
    send(&mut s, 0, "Tidy up");
    s.apply(Event::Started { session: "new".into(), how: How::Chat });
    s.apply(Event::Sessions(vec![session("cart", "shop", Status::Done)]));
    assert_eq!(shows(&s), [&Show::Session("new".into())]);
    s.apply(Event::Sessions(vec![session("new", "shop", Status::Working)]));
    s.apply(Event::Sessions(vec![]));
    assert_eq!(shows(&s), [&Show::NEW]);
}

#[test]
fn words_that_did_not_go_out_come_back() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    send(&mut s, 0, "Also Norway");
    let (session, unsent) = (Some("cart".into()), Some("Also Norway".into()));
    s.apply(Event::Failed { session, why: "No network".into(), unsent });
    assert_eq!(s.draft(&Show::Session("cart".into())), "Also Norway");
}

#[test]
fn holding_stop_stops_the_agents_that_still_work() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    let agent = |id: &str, status| Agent { id: id.into(), status, ..Agent::default() };
    let list = vec![agent("one", Status::Working), agent("two", Status::Done)];
    s.apply(Event::Agents { session: "cart".into(), list });
    let stop = |id: &str| Act::Stop { session: id.into() };
    let acts = s.on(Input::StopAll(key(&s, 0)));
    assert_eq!(acts, [stop("cart"), stop("one")]);
    s.apply(Event::Session(session("cart", "shop", Status::Stopped)));
    assert_eq!(s.doing("cart"), "Stopped, with 1 agent");
    assert_eq!(s.on(Input::StopAll(key(&s, 0))), []);
}

#[test]
fn effort_moves_inside_what_the_model_knows() {
    let mut s = state();
    s.models[0].efforts = ["low", "medium", "high"].map(String::from).into();
    s.on(Input::Go("cart".into()));
    let pane = key(&s, 0);
    assert_eq!(s.efforts(Some("cart")).1, 1);
    let acts = s.on(Input::Effort { pane, to: 2 });
    assert!(
        matches!(&acts[..], [Act::Choose { session: Some(id), pick }] if id == "cart" && pick.effort.as_deref() == Some("high"))
    );
    assert_eq!((s.efforts(Some("cart")).1, s.naming), (2, Some(pane)));
    assert_eq!(s.on(Input::Effort { pane, to: 3 }), []);
    assert_eq!(s.on(Input::Effort { pane, to: 2 }), []);
    s.on(Input::Named);
    assert_eq!(s.naming, None);
}

const STRIP: Area = Area { x: 200.0, y: 0.0, w: 500.0, h: 40.0 };

fn areas(count: usize) -> Vec<Area> {
    let side = |y, h| Area { x: 700.0, y, w: 500.0, h };
    let main = Area { x: 200.0, y: 40.0, w: if count == 1 { 1000.0 } else { 500.0 }, h: 700.0 };
    match count {
        1 => vec![main],
        2 => vec![main, side(40.0, 700.0)],
        _ => vec![main, side(40.0, 350.0), side(390.0, 350.0)],
    }
}

fn land(s: &State, held: &Held, x: f32, y: f32) -> Option<(Land, &'static str)> {
    let place = s.landing(held, (x, y), STRIP, &areas(s.panes().len()))?;
    Some((place.0, place.1.map_or("", |p| p.1)))
}

#[test]
fn a_session_lands_beside_above_below_or_in_place_of_a_pane() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    let held = Held::Session("page".into());
    assert_eq!(land(&s, &held, 300.0, 10.0), Some((Land::Strip, "")));
    assert_eq!(land(&s, &held, 300.0, 300.0), Some((Land::In(0), "Beside")));
    assert_eq!(land(&s, &held, 1100.0, 300.0), Some((Land::In(1), "Beside")));
    assert_eq!(land(&s, &held, 100.0, 300.0), None);
    s.on(Input::Drop { held: held.clone(), land: Land::In(1) });
    assert_eq!(shows(&s), [&Show::Session("cart".into()), &Show::Session("page".into())]);
    let photos = Held::Session("photos".into());
    assert_eq!(land(&s, &photos, 900.0, 60.0), Some((Land::In(1), "Above")));
    assert_eq!(land(&s, &photos, 900.0, 700.0), Some((Land::In(2), "Below")));
    s.on(Input::Drop { held: photos, land: Land::In(2) });
    let menu = Held::Session("old".into());
    assert_eq!(land(&s, &menu, 900.0, 60.0), Some((Land::Over(1), "Replace")));
    s.on(Input::Drop { held: menu, land: Land::Over(1) });
    assert_eq!(shows(&s)[1], &Show::Session("old".into()));
    assert_eq!(s.panes().len(), 3);
}

#[test]
fn a_session_that_is_here_only_moves_and_on_the_strip_it_gets_a_tab() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Drop { held: Held::Session("page".into()), land: Land::In(1) });
    s.on(Input::Drop { held: Held::Session("page".into()), land: Land::In(0) });
    assert_eq!(shows(&s), [&Show::Session("page".into()), &Show::Session("cart".into())]);
    s.on(Input::Drop { held: Held::Session("photos".into()), land: Land::Strip });
    assert_eq!((s.desk().tabs.len(), s.desk().cur), (2, 1));
    s.on(Input::Drop { held: Held::Session("cart".into()), land: Land::Strip });
    assert_eq!((s.desk().tabs.len(), s.desk().cur), (2, 0));
}

#[test]
fn a_tab_swaps_with_others_and_joins_the_one_shown() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::OpenTab("page".into()));
    s.on(Input::OpenTab("photos".into()));
    let photos = key(&s, 0);
    s.on(Input::Swap { tab: photos, to: 0 });
    s.on(Input::Swap { tab: photos, to: 0 });
    assert_eq!((s.desk().cur, shows(&s)), (0, vec![&Show::Session("photos".into())]));
    let own = Held::Tab(key(&s, 0));
    assert_eq!(land(&s, &own, 300.0, 300.0), None);
    let cart = Held::Tab(s.desk().tabs[1][0].key);
    s.on(Input::Drop { held: cart, land: Land::In(1) });
    assert_eq!(s.desk().tabs.len(), 2);
    assert_eq!(shows(&s), [&Show::Session("photos".into()), &Show::Session("cart".into())]);
}

#[test]
fn a_dragged_tab_never_undoes_its_own_swap() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::OpenTab("page".into()));
    let tab = s.desk().tabs[0][0].key;
    let held = Held::Tab(tab);
    // Tabs of any two widths, and every place the pointer can be.
    for (own, other) in [(50.0, 400.0), (120.0, 120.0), (400.0, 50.0)] {
        for x in 0..450 {
            s.on(Input::Swap { tab, to: 0 });
            let x = x as f32;
            let areas = [Area { w: own, ..Area::default() }, Area { x: own, w: other, ..Area::default() }];
            let Some((_, to)) = s.passes(&held, x, &areas) else { continue };
            s.on(Input::Swap { tab, to });
            let areas = [Area { w: other, ..Area::default() }, Area { x: other, w: own, ..Area::default() }];
            assert_eq!(s.passes(&held, x, &areas), None, "{own} and {other} wide, at {x}");
        }
    }
    let areas = [Area { w: 100.0, ..Area::default() }, Area { x: 100.0, w: 100.0, ..Area::default() }];
    s.on(Input::Swap { tab, to: 0 });
    assert_eq!(s.passes(&held, 120.0, &areas), None);
    assert_eq!(s.passes(&held, 170.0, &areas), Some((tab, 1)));
}

#[test]
fn a_pane_swaps_only_with_another_pane() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Side(Tool::Changes));
    let held = Held::Pane(key(&s, 1));
    assert_eq!(land(&s, &held, 900.0, 300.0), None);
    assert_eq!(land(&s, &held, 300.0, 10.0), None);
    assert_eq!(land(&s, &held, 300.0, 300.0), Some((Land::Swap(0), "Swap")));
    s.on(Input::Drop { held, land: Land::Swap(0) });
    assert!(matches!(shows(&s)[0], Show::Tool { tool: Tool::Changes, .. }));
}

#[test]
fn a_small_window_gives_a_dropped_session_the_room_of_the_left_side() {
    let mut s = state();
    s.on(Input::Width(700.0));
    s.on(Input::Go("cart".into()));
    s.on(Input::Drop { held: Held::Session("page".into()), land: Land::In(1) });
    assert!(s.slim);
    assert_eq!(land(&s, &Held::Session("photos".into()), 900.0, 60.0), Some((Land::Over(1), "Replace")));
    s.on(Input::Close(key(&s, 1)));
    assert!(!s.slim);
}

#[test]
fn a_session_put_beside_from_the_keyboard_keeps_to_the_room_there_is() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    for id in ["photos", "page", "old"] {
        s.on(Input::Drop { held: Held::Session(id.into()), land: Land::In(1) });
    }
    assert_eq!(s.panes().len(), 3);
    assert!(s.panes().iter().any(|p| p.show.chat().is_some_and(|c| c == "old")), "the last one asked for is there");
    s.on(Input::Width(700.0));
    s.on(Input::NewTab(None));
    s.on(Input::Go("cart".into()));
    s.on(Input::OpenTab("menu".into()));
    for id in ["photos", "page"] {
        s.on(Input::Drop { held: Held::Session(id.into()), land: Land::In(1) });
    }
    assert_eq!(s.panes().len(), 2, "a narrow window has room for one beside");
}

#[test]
fn a_tab_dropped_into_another_leaves_what_was_beside_it() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Side(Tool::Changes));
    s.on(Input::OpenTab("page".into()));
    let held = Held::Tab(s.desk().tabs[0][0].key);
    s.on(Input::Drop { held, land: Land::In(1) });
    assert_eq!(shows(&s), [&Show::Session("page".into()), &Show::Session("cart".into())]);
    let rest = &s.desk().tabs[0];
    assert_eq!((s.desk().tabs.len(), rest.len()), (2, 1));
    assert!(matches!(rest[0].show, Show::Tool { tool: Tool::Changes, .. }));
}

#[test]
fn nothing_dropped_takes_the_place_of_a_shell() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::Side(Tool::Terminal));
    s.on(Input::Side(Tool::Terminal));
    let two = shells(&s);
    let held = Held::Session("page".into());
    assert_eq!(land(&s, &held, 1100.0, 100.0), None);
    s.on(Input::Drop { held, land: Land::Over(1) });
    assert_eq!(shells(&s), two);
}

#[test]
fn a_menu_goes_with_the_pane_it_was_opened_from() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::OpenTab("page".into()));
    let pane = key(&s, 0);
    s.on(Input::Menu { menu: Menu::Model, pane });
    s.apply(Event::Gone("page".into()));
    assert_eq!(s.float, None);
    assert_eq!(s.on(Input::Take), []);
    assert_eq!(s.model_name(None), "OPUS", "the next session's model is as it was");
    s.on(Input::OpenTab("photos".into()));
    let pane = key(&s, 0);
    s.on(Input::Find(Some(pane)));
    s.apply(Event::Gone("photos".into()));
    assert_eq!(s.float, None, "so does a search for that pane's message");
}

#[test]
fn the_switcher_goes_to_the_tab_that_was_lit_whatever_closed_meanwhile() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.on(Input::OpenTab("photos".into()));
    s.on(Input::OpenTab("page".into()));
    s.on(Input::Switch(-1));
    s.apply(Event::Gone("cart".into()));
    s.on(Input::Release);
    assert_eq!(shows(&s), [&Show::Session("photos".into())]);
    s.on(Input::OpenTab("menu".into()));
    s.on(Input::Switch(-1));
    s.apply(Event::Gone("page".into()));
    s.on(Input::Release);
    assert_eq!(shows(&s), [&Show::Session("menu".into())], "a lit tab that went is not gone to");
}

#[test]
fn a_session_that_went_while_it_was_held_lands_nowhere() {
    let mut s = state();
    s.on(Input::Go("cart".into()));
    s.apply(Event::Gone("page".into()));
    for land in [Land::Strip, Land::In(1), Land::Over(0)] {
        assert_eq!(s.on(Input::Drop { held: Held::Session("page".into()), land }), []);
    }
    assert_eq!((s.desk().tabs.len(), shows(&s)), (1, vec![&Show::Session("cart".into())]));
}

#[test]
fn a_request_that_was_cut_off_is_sent_again() {
    let mut s = state();
    let problem = Block::Problem { text: "This run ended when the app closed.".into() };
    let blocks = vec![you("First"), ended(), you("Then this"), problem];
    s.apply(Event::Chat { session: "page".into(), at: 0, blocks });
    let again = s.on(Input::Again("page".into()));
    assert_eq!(again, [Act::Send { session: "page".into(), text: "Then this".into() }]);
    assert_eq!(s.on(Input::Again("cart".into())), [], "nothing was asked there");
}
