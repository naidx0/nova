//! Skills that lie where one agent keeps its own, and how they come to all. Of the files there only the names and the
//! first lines are read, and the rest only of what the person wants to have.
use super::{Host, Package, carries, heading, list, real_folder, received, told_all};
use crate::{failed, lock};
use nova_model::{ActId, No, OwnSkill, OwnSkills};
use nova_store::Keep;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

const MOST: usize = 1024;

/// By the folder of each, with where it lies. No link is followed: what it leads to is not the agent's own.
fn found(home: &Path) -> BTreeMap<String, (OwnSkill, PathBuf)> {
    let mut all: BTreeMap<String, (OwnSkill, PathBuf)> = BTreeMap::new();
    for (agent, place) in nova_agents::SKILLS {
        let root = home.join(place);
        let Some(entries) = real_folder(&root).then(|| fs::read_dir(&root).ok()).flatten() else { continue };
        for entry in entries.take(MOST).flatten() {
            let Ok(key) = entry.file_name().into_string() else { continue };
            let (folder, file) = (entry.path(), entry.path().join("SKILL.md"));
            let own = carries::is_key(&key) && real_folder(&folder);
            if !own || !file.symlink_metadata().is_ok_and(|it| it.is_file()) {
                continue;
            }
            let Ok(Some((name, description))) = fs::File::open(&file).and_then(heading) else { continue };
            match all.get_mut(&key) {
                Some((it, _)) if it.name == name && it.description == description => {
                    if !it.agents.iter().any(|it| it == agent) {
                        it.agents.push(agent.into());
                    }
                }
                // Another one under that name. When the first is here, all have that.
                Some(_) => {}
                None => {
                    let it = OwnSkill { key: key.clone(), agents: vec![agent.into()], name, description };
                    all.insert(key, (it, folder));
                }
            }
        }
    }
    all
}

impl Host {
    /// Brings those that are named, and says what is left. One that is here by now is not brought again.
    pub(crate) fn own_skills(self: &Arc<Self>, bring: &[String]) -> Result<OwnSkills, No> {
        let Some(home) = self.home.clone() else { return Ok(OwnSkills::default()) };
        let _one = lock(&self.skills_move);
        let mut own = found(&home);
        let mut here = list(Some(&home), &self.folder.join(crate::servers::PLUGINS), &[]);
        self.plugin_skills(&mut here, &[])?;
        own.retain(|key, (it, _)| {
            home.join(".agents/skills").join(key).symlink_metadata().is_err()
                && here.iter().all(|here| here.skill.name != it.name)
        });
        let (mut stays, mut came) = (vec![], false);
        for key in bring {
            let Some((it, folder)) = own.get(key) else { continue };
            match self.takes_own(&home, key, folder) {
                Ok(()) => {
                    came = true;
                    own.remove(key);
                }
                Err(why) => stays.push((it.name.clone(), why)),
            }
        }
        if came {
            self.write(Keep::Disk, told_all).map_err(failed)?;
        }
        Ok(OwnSkills { skills: own.into_values().map(|it| it.0).collect(), stays })
    }

    /// A copy. The agent keeps its own.
    fn takes_own(self: &Arc<Self>, home: &Path, key: &str, folder: &Path) -> Result<(), String> {
        let (files, at) = carries::read(folder)?;
        let id = ActId::new();
        Package { name: key.into(), files, at }.install(self, home, id, id.0).map_err(|no| no.words)?;
        self.write(Keep::Disk, |w| received(w, id)).map_err(|e| failed(e).words)
    }
}
