//! Skills that lie only where one agent keeps its own: what is said of them, and how they come to all.
use crate::desk;

use desk::{Engine, Window};
use nova_model::*;
use std::{fs, path::Path};

/// Where the maker of each says that it keeps the skills of a person.
const PLACES: [(&str, &str); 7] = [
    ("claude", ".claude/skills"),
    ("codex", ".codex/skills"),
    ("antigravity", ".gemini/config/skills"),
    ("grok", ".grok/skills"),
    ("omp", ".omp/agent/skills"),
    ("devin", ".config/devin/skills"),
    ("opencode", ".config/opencode/skills"),
];

fn skill(base: &Path, place: &str, name: &str) -> std::path::PathBuf {
    let folder = base.join(place).join(name);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("SKILL.md"), format!("---\nname: {name}\ndescription: About {name}.\n---\nDo it.\n"))
        .unwrap();
    folder
}

async fn own(w: &mut Window, bring: &[&str]) -> OwnSkills {
    let (before, errors) = (w.got.len(), w.no.len());
    w.send(Up::Get { id: 61, get: Get::OwnSkills(bring.iter().map(|it| (*it).into()).collect()) });
    w.until("the skills of the agents", |w| w.got.len() > before || w.no.len() > errors).await;
    assert_eq!(w.no.len(), errors, "{:?}", w.no);
    let Got::OwnSkills(own) = w.got.pop().unwrap() else { panic!("not the skills of the agents") };
    own
}

fn names(own: &OwnSkills) -> Vec<&str> {
    own.skills.iter().map(|it| &*it.name).collect()
}

#[tokio::test]
async fn skills_of_one_agent_are_told_and_nothing_is_copied_before_one_says_so() {
    let data = tempfile::tempdir().unwrap();
    for (agent, place) in PLACES {
        skill(data.path(), place, &format!("of-{agent}"));
    }
    skill(data.path(), ".claude/skills", "twice");
    skill(data.path(), ".codex/skills", "twice");
    skill(data.path(), ".codex/skills/.system", "by-the-maker");
    skill(data.path(), ".claude/skills", "here");
    skill(data.path(), ".agents/skills", "here");
    fs::write(data.path().join(".claude/skills/README.md"), "no skill").unwrap();
    fs::create_dir_all(data.path().join(".claude/skills/empty")).unwrap();
    let _engine = Engine::start(data.path());
    let mut w = Window::open(data.path());

    let told = own(&mut w, &[]).await;
    let mut want: Vec<_> = PLACES.iter().map(|it| format!("of-{}", it.0)).collect();
    want.push("twice".into());
    want.sort();
    assert_eq!(names(&told), want);
    for (agent, _) in PLACES {
        let it = told.skills.iter().find(|it| it.name == format!("of-{agent}")).unwrap();
        assert_eq!((&it.agents, &*it.description), (&vec![agent.to_owned()], &*format!("About of-{agent}.")));
    }
    assert_eq!(told.skills.last().unwrap().agents, ["claude", "codex"]);
    let there = || fs::read_dir(data.path().join(".agents/skills")).unwrap().count();
    assert_eq!(there(), 1, "only looked at");

    let left = own(&mut w, &["of-codex", "twice"]).await;
    assert!(left.stays.is_empty() && !names(&left).contains(&"twice") && !names(&left).contains(&"of-codex"));
    assert_eq!(there(), 3);
    for (from, name) in [(".codex/skills", "of-codex"), (".claude/skills", "twice")] {
        let read = |place: &str| fs::read(data.path().join(place).join(name).join("SKILL.md")).unwrap();
        assert_eq!(read(from), read(".agents/skills"), "the agent keeps its own");
    }
    // Once more, as after a line that broke.
    assert_eq!(own(&mut w, &["twice"]).await, left);
}

#[tokio::test]
async fn one_with_a_key_or_a_way_out_stays_and_says_why() {
    let data = tempfile::tempdir().unwrap();
    let key = skill(data.path(), ".claude/skills", "pays");
    fs::write(key.join("notes.md"), format!("token: ghp_{}", "a1B2c3D4".repeat(5))).unwrap();
    skill(data.path(), ".claude/skills", "plain");
    let _engine = Engine::start(data.path());
    let mut w = Window::open(data.path());
    let left = own(&mut w, &["pays", "plain", "../pays", "nobody"]).await;
    assert_eq!(names(&left), ["pays"]);
    let [(name, why)] = &left.stays[..] else { panic!("{:?}", left.stays) };
    assert!(name == "pays" && why.starts_with("It contains a key") && !why.contains("ghp_"), "{why}");
    assert!(!data.path().join(".agents/skills/pays").exists());
    assert!(data.path().join(".agents/skills/plain/SKILL.md").is_file());
}

/// Claude Code finds a skill of all agents over a link in its own folder. That is none of its own.
#[cfg(unix)]
#[tokio::test]
async fn a_link_is_not_followed() {
    let data = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let far = skill(other.path(), "x", "far");
    fs::create_dir_all(data.path().join(".claude/skills")).unwrap();
    std::os::unix::fs::symlink(&far, data.path().join(".claude/skills/far")).unwrap();
    fs::create_dir_all(data.path().join(".grok")).unwrap();
    std::os::unix::fs::symlink(other.path().join("x"), data.path().join(".grok/skills")).unwrap();
    let inner = data.path().join(".codex/skills/inner");
    fs::create_dir_all(&inner).unwrap();
    std::os::unix::fs::symlink(far.join("SKILL.md"), inner.join("SKILL.md")).unwrap();
    let _engine = Engine::start(data.path());
    let mut w = Window::open(data.path());
    assert_eq!(own(&mut w, &["far", "inner"]).await, OwnSkills::default());
}
