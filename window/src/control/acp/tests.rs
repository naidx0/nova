use super::super::tests::connected;
use crate::tests::{ACP_PROTOCOL as PROTOCOL, Screen, saved_acp as fake};
use stencil_ui::{Key, Modifiers};

#[test]
fn protocol() {
    fake::protocol();
}

fn present(s: &Screen, label: &str) -> bool {
    s.window.nova.desk.agents_at(0).is_some_and(|all| {
        all.iter()
            .any(|it| it.label == label && it.signed_in == Some(true) && it.models.iter().any(|m| m.id == "small"))
    })
}

fn pictures(s: &mut Screen, state: &str) {
    for frame in ["gray", "black"] {
        s.window.nova.act(|d| d.set("frame", frame));
        s.shots(&format!("acp-{state}-{frame}"), &[(480.0, 860.0), (1060.0, 1000.0)], 400.0);
    }
}

#[test]
fn a_connected_choice_names_the_service_and_the_operation_before_and_after_the_answer() {
    use crate::talk::tests::{hears, thing};
    use nova_model::{Answer, Ask, AskId, AskKind, AskState, Body, Tool, Wants};

    let mut s = Screen::new();
    s.say("say Ready");
    s.until("it rests", |s| s.says(".answer").contains("Ready") && !s.window.nova.desk.paper(thing(s)).works);
    let ask = |key: &str, operation: &str, state| {
        let tool = Tool::Other(format!("nova use_tool shop/{key}"));
        Body::Ask(Ask {
            id: AskId::new(),
            kind: AskKind::Permission { tool, target: operation.into(), always: true },
            text: "Use this tool on shop?".into(),
            why: "what: tea".into(),
            window: None,
            needs: None,
            would: None,
            helper: None,
            wants: Wants::Leave,
            state,
        })
    };
    hears(
        &mut s,
        [
            ask("0123456789abcdef", "find", AskState::Answered(Answer::AllowAlways)),
            ask("0123456789abcdee", "buy", AskState::Open),
        ],
    );
    pictures(&mut s, "permission");
    assert_eq!(s.says(".answered code"), "find on shop");
    assert!(s.says(".question").contains("shop"));
    assert_eq!(s.says(".question .output"), "buy");
    assert!(!s.text().contains("nova use_tool") && !s.text().contains("0123456789"));
}

#[test]
fn add_an_acp_agent_from_the_list_and_another_by_command() {
    let mut s = Screen::with(|data| fake::install(data, "Maple", PROTOCOL, "already"));
    connected(&mut s);
    s.press("#add-agent");
    s.until("a local offer", |s| s.says("#acp-choice-0").contains("Maple"));
    assert!(!present(&s, "Maple"));
    pictures(&mut s, "list");
    s.press("#acp-choice-0");
    s.press("#acp-add");
    s.until("Maple in the agent picker", |s| present(s, "Maple"));
    s.until("Maple in Settings", |s| s.says("#program-1").contains("Maple"));
    assert!(s.all("#acp-command").is_empty());
    s.press("#add-agent");
    s.press("#acp-name");
    s.types("Birch");
    s.press("#acp-command");
    s.types("missing-acp");
    assert_eq!(s.window.ui.focused(), Some(s.one("#acp-command")));
    assert_eq!(s.window.ui.input_value(s.one("#acp-command")), "missing-acp");
    assert_eq!(s.window.ui.input_value(s.one("#acp-name")), "Birch");
    s.key(Key::Enter, Modifiers::default());
    s.until("a useful error", |s| s.says("#acp-status").contains("full path"));
    assert!(!present(&s, "Birch"));
    pictures(&mut s, "retry");
    s.press("#acp-command");
    s.takes_all();
    s.types(&fake::command(PROTOCOL, "legacy"));
    s.key(Key::Enter, Modifiers::default());
    s.until("Birch in the agent picker", |s| present(s, "Birch"));
    s.until("Birch in Settings", |s| s.says("#program-2").contains("Birch"));
    s.press("#program-2 .entry");
    s.press("#program-2 [data-does=\"usual\"]");
    s.until("the default for new sessions", |s| s.says("#program-2").contains("Default agent"));
    pictures(&mut s, "added");
    if s.all("#program-2 [data-does=\"more\"]").is_empty() {
        s.press("#program-2 .entry");
    }
    s.press("#program-2 [data-does=\"more\"]");
    s.choose("Remove");
    s.until("only Maple remains", |s| !present(s, "Birch") && s.all("#program-2").is_empty());
    assert!(present(&s, "Maple"));
    s.press("#add-agent");
    s.press("#acp-name");
    s.types("Alder");
    s.press("#acp-command");
    s.types(&fake::command(PROTOCOL, "switch"));
    s.press("#acp-add");
    s.until("Alder in the agent picker", |s| present(s, "Alder"));
    s.until("Alder in Settings", |s| s.says("#program-2").contains("Alder"));
    s.press("#add-agent");
    s.press("#acp-command");
    s.types("one more");
    s.key(Key::Escape, Modifiers::default());
    assert!(s.all("#acp-command").is_empty());
    assert!(!s.all("#add-agent").is_empty());
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.press(".model");
    s.until("Maple's models", |s| s.each(".model-one").iter().any(|it| it == "Small"));
    assert!(s.says(".models").contains("Maple"));
    assert!(!s.says(".models").contains("Birch"));
    assert!(s.says(".models").contains("Alder"));
    assert_eq!(s.each(".model-one").iter().filter(|it| *it == "Small").count(), 2);
    pictures(&mut s, "picker");
    // Both programs call it Small. The name chosen in the search must decide which one answers.
    s.press(".models-field");
    s.types("Alder");
    s.until("only Alder's Small", |s| s.each(".model-one").iter().filter(|it| *it == "Small").count() == 1);
    assert!(!s.says(".models").contains("Maple"));
    let row = s.all(".model-one").into_iter().find(|it| s.window.ui.text_content(*it) == "Small").unwrap();
    s.press_with(row, stencil_ui::PointerButton::Primary);
    s.run(300.0);
    assert!(s.says(".model").contains("Small"));
    let here = s.window.nova.here().unwrap();
    let d = &s.window.nova.desk;
    let pick = d.pick_of(here).unwrap();
    let agent = d.agents_at(0).unwrap().iter().find(|it| it.name == pick.agent).unwrap();
    assert_eq!((agent.label.as_str(), pick.model.as_deref()), ("Alder", Some("small")));
    let field = format!("#{}", crate::nova::box_id(here));
    s.press(&field);
    assert_eq!(s.window.ui.focused(), Some(s.one(&field)));
    s.say("hello");
    s.until("the typed message", |s| s.says(".bubble p") == "hello");
    s.until("the program chosen in the picker answers", |s| s.says(".answer").contains("Hello there"));
    let session = s.window.nova.desk.thing(s.window.nova.here().unwrap()).unwrap();
    assert!(
        matches!(&session.kind, nova_model::Kind::Thread { pick: Some(it) } if it.agent == pick.agent && it.model == pick.model)
    );
}
