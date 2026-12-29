//! The list prices: a copy is in the program, and a newer one is fetched while somebody looks at what was used.

use crate::{Host, lock, updates};
use nova_model::{
    Ms, Spent,
    health::Tokens,
    prices::{Price, Prices},
};
use nova_store::now;
use std::{fs, sync::Arc, time::SystemTime};

/// Where LiteLLM keeps its list for everybody. Who asks says nothing about the person or what they use.
pub(crate) const LIST: &str =
    "https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json";
const DAY: Ms = 24 * 60 * 60_000;

/// What is known now, and when somebody asked for it last.
#[derive(Default)]
pub(crate) struct Known {
    list: Option<Arc<Prices>>,
    asked: Ms,
}

/// What an answer cost: as its program says, else at the list price. Nothing when that model has none.
pub(crate) fn dollars(
    price: &dyn Fn(&str, &str) -> Option<Price>,
    agent: &str,
    model: &str,
    spent: &Spent,
) -> Option<f64> {
    spent.dollars.or_else(|| Some(price(agent, model)?.dollars_of_many(&Tokens::of(spent))))
}

impl Host {
    /// What a model of an agent costs at the list prices of its maker.
    pub(crate) fn price(self: &Arc<Self>) -> impl Fn(&str, &str) -> Option<Price> + use<> {
        let file = self.folder.join("prices.json");
        let mut known = lock(&self.prices);
        let list = known.list.clone().unwrap_or_else(|| {
            let read = || serde_json::from_slice(&fs::read(&file).ok()?).ok();
            let list = Prices::over(read().unwrap_or_default(), Prices::shipped());
            let at = fs::metadata(&file).and_then(|it| it.modified()).ok();
            let at = at.and_then(|it| it.duration_since(SystemTime::UNIX_EPOCH).ok());
            known.asked = at.map_or(0, |it| it.as_millis() as Ms);
            known.list.insert(Arc::new(list)).clone()
        });
        if let Some(from) = self.limits.prices.filter(|_| now() - known.asked >= DAY) {
            known.asked = now();
            let host = self.clone();
            tokio::spawn(async move {
                // Without the web the prices that are here stay, and tomorrow is another day.
                let Ok(said) = updates::asked(from).await else { return };
                let Some(newer) = Prices::of_list(updates::unzipped(&said)) else { return };
                if let Ok(json) = serde_json::to_vec(&newer) {
                    let new = file.with_extension("new");
                    _ = fs::write(&new, json).and_then(|()| fs::rename(&new, &file));
                }
                lock(&host.prices).list = Some(Arc::new(newer.over(Prices::shipped())));
            });
        }
        move |agent, model| list.of(&nova_agents::priced_as(agent, model))
    }
}
