//! The person's data for Home, Factory and Automations, in-process through seq-shell's Home and Factory methods
//! (`Api::home_overview`, `factory_board`, `home_call`, ..., over core's `homeapi`), which run against the app's store,
//! the factory store `factory.json` names, the clock, the system time zone and the spend in `usage.db`. One
//! subscription to the app's events reloads each area when its topic arrives, so the pages stay live with no polling.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext, Entity, Global, SharedString, Subscription};
use nova_kit::marks::{Family, MarkSpec};
use nova_data::sequence_core::chatapi::ApiError;
use nova_data::sequence_core::teammates::Teammate;
use nova_data::serde_json::Value;
use nova_data::{jiff, Api, AppEvent};

use super::ui::{Mate, Who};

/// What the three areas call: the Api and the data folder (`usage.db`).
#[derive(Clone)]
pub struct Back {
    pub api: Arc<Api>,
    pub data: PathBuf,
}

/// The running app's back end; `None` for scenes, tests without one, and `SEQUENCE_EMPTY`.
pub fn back(cx: &App) -> Option<Back> {
    cx.try_global::<nova_data::Data>().map(|d| Back { api: d.api.clone(), data: d.paths.data.clone() })
}

impl Back {
    /// One Home or Factory command (docs/CORE-API.md "Home and Factory back ends"), as `seqd home` runs it.
    pub fn call(&self, cmd: &str, args: Value) -> Result<Value, ApiError> {
        self.api.home_call(cmd, args)
    }
}

/// The areas that read the back end, and the topics that change each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Home,
    Factory,
    Automations,
}

/// Which areas an event changes (none for the rest: chat streams, peers, settings).
pub fn areas(topic: &str) -> &'static [Area] {
    match topic {
        "waiting://changed" | "pilots://status" | "goal://changed" | "control://changed" | "sandboxes://changed" | "peers://device_question" | "peers://ws_invite" => &[Area::Home],
        "factory://changed" => &[Area::Home, Area::Factory],
        "automation://scheduler" => &[Area::Automations],
        // A finished side thread may now wait on a merge; a run ending changes the running count.
        "thread://worktree" | "thread://settlement" => &[Area::Home],
        // A question nobody was at the run for (a Pilot's own work) was stored or settled: Needs you lists it.
        "routines://inbox" => &[Area::Home],
        // The CLIs' logs landed in usage.db (data::usage_watch): Usage and the plan limits read again.
        "usage://ingested" => &[Area::Home],
        _ => &[],
    }
}

type Reload = fn(&mut App);

/// The live subscription: one per app, installed by the first page that reads real data.
struct Live {
    _sub: Subscription,
}

struct LiveGlobal {
    _live: Entity<Live>,
    reloads: Vec<(Area, Reload)>,
    pending: [bool; 3],
    dirty: [bool; 3],
    queued: bool,
}

impl Global for LiveGlobal {}

fn area_ix(a: Area) -> usize {
    match a {
        Area::Home => 0,
        Area::Factory => 1,
        Area::Automations => 2,
    }
}

fn area_visible(area: Area, cx: &App) -> bool {
    let mut saw_nova = false;
    for w in cx.windows() {
        let Some(nova) = w.downcast::<crate::Nova>() else { continue };
        saw_nova = true;
        let on = nova
            .read(cx)
            .map(|n| match area {
                Area::Home => matches!(n.route.host(), nova_shell::Route::Home | nova_shell::Route::Factory | nova_shell::Route::Tokens),
                Area::Factory => matches!(n.route.host(), nova_shell::Route::Factory),
                Area::Automations => matches!(n.route.host(), nova_shell::Route::Automations | nova_shell::Route::Automation(_)),
            })
            .unwrap_or(false);
        if on {
            return true;
        }
    }
    !saw_nova
}

/// Reloads `area` now if events arrived while no window was showing it.
pub(crate) fn flush_if_dirty(area: Area, cx: &mut App) {
    if !cx.has_global::<LiveGlobal>() {
        return;
    }
    let ix = area_ix(area);
    let reload = {
        let g = cx.global_mut::<LiveGlobal>();
        if !std::mem::replace(&mut g.dirty[ix], false) {
            None
        } else {
            g.reloads.iter().find(|(a, _)| *a == area).map(|(_, r)| *r)
        }
    };
    if let Some(r) = reload {
        r(cx);
    }
}

/// Registers `reload` for `area` (once per area) and starts listening to the app's events when the app reads real
/// data. Coalesces bursts into one deferred pass and marks off-screen areas dirty instead of blocking Chat/Settings.
pub fn listen(area: Area, reload: Reload, cx: &mut App) {
    let Some(bus) = nova_data::bus(cx) else { return };
    if !cx.has_global::<LiveGlobal>() {
        let live = cx.new(|cx| Live {
            _sub: cx.subscribe(&bus, |_, _, ev: &AppEvent, cx| {
                // A limits probe is done: only the plans are read again (a Home reload keeps them as they were).
                if ev.topic == "usage://limits" {
                    super::real::plans_changed(cx);
                }
                let hit = areas(&ev.topic);
                if hit.is_empty() || !cx.has_global::<LiveGlobal>() {
                    return;
                }
                let queue = {
                    let g = cx.global_mut::<LiveGlobal>();
                    for &a in hit {
                        g.pending[area_ix(a)] = true;
                    }
                    if g.queued {
                        false
                    } else {
                        g.queued = true;
                        true
                    }
                };
                if !queue {
                    return;
                }
                cx.defer(move |cx| {
                    if !cx.has_global::<LiveGlobal>() {
                        return;
                    }
                    let mut to_run: Vec<Reload> = Vec::new();
                    let mut bump_factory = false;
                    let pending = {
                        let g = cx.global_mut::<LiveGlobal>();
                        g.queued = false;
                        std::mem::take(&mut g.pending)
                    };
                    for a in [Area::Home, Area::Factory, Area::Automations] {
                        let ix = area_ix(a);
                        if !pending[ix] {
                            continue;
                        }
                        if area_visible(a, cx) {
                            let g = cx.global_mut::<LiveGlobal>();
                            g.dirty[ix] = false;
                            if let Some((_, r)) = g.reloads.iter().find(|(k, _)| *k == a) {
                                to_run.push(*r);
                            }
                        } else {
                            cx.global_mut::<LiveGlobal>().dirty[ix] = true;
                            if a == Area::Factory {
                                bump_factory = true;
                            }
                        }
                    }
                    if bump_factory {
                        crate::pages::factory::bump(cx);
                    }
                    if !to_run.is_empty() {
                        for r in to_run {
                            r(cx);
                        }
                        cx.refresh_windows();
                    }
                });
            }),
        });
        cx.set_global(LiveGlobal { _live: live, reloads: Vec::new(), pending: [false; 3], dirty: [false; 3], queued: false });
    }
    let g = cx.global_mut::<LiveGlobal>();
    if !g.reloads.iter().any(|(a, _)| *a == area) {
        g.reloads.push((area, reload));
    }
}

/// A pilot's raw look: the one saved on its profile, else one drawn from its id. [`mate_of`] wears it as the Pilot
/// (`known`: its lean and clock), as the sidebar does.
pub fn spec_of(t: &Teammate) -> MarkSpec {
    match &t.pilot.mark {
        Some(m) => {
            let s = MarkSpec::new(Family::parse(&m.family).unwrap_or(Family::Lines), m.lines.clamp(2, 8) as u8, m.angle as f32, m.seed as u64);
            match m.colour {
                Some(c) => s.colour(c as usize),
                None => s,
            }
        }
        None => MarkSpec::from_seed(seed(&t.id)),
    }
}

/// FNV-1a: a stable seed from a pilot's id.
pub fn seed(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// The person's pilot as rows draw it.
pub fn mate_of(t: &Teammate) -> Mate {
    Mate { id: t.id.clone().into(), name: t.name.clone().into(), spec: nova_kit::marks::spec::known(&t.id, spec_of(t)) }
}

/// The person's pilot as rows draw it.
pub fn mate(t: &Teammate) -> Who {
    Who::Mate(mate_of(t))
}

/// Who asks or did something: the pilot `id` names when the roster has it, else `who` as an agent or automation.
pub fn who_of(id: Option<&str>, who: &str, roster: &[Teammate]) -> Who {
    match id.and_then(|id| roster.iter().find(|t| t.id == id)) {
        Some(t) => mate(t),
        None if who.is_empty() => Who::Agent("Board".into()),
        None => Who::Agent(who.to_string().into()),
    }
}

/// A model id as the catalog spells it ("composer-2" is "Composer 2", "claude-sonnet-4-5" is "Sonnet 5.5"); an
/// unknown id reads as itself.
pub fn model_name(id: &str) -> SharedString {
    let key = |s: &str| s.to_ascii_lowercase().replace(['.', ' ', '_'], "-");
    let want = key(id.trim_start_matches("claude-").trim_start_matches("openai/").trim_start_matches("anthropic/"));
    nova_kit::catalog::MODELS.iter().find(|m| key(m.name) == want).map(|m| SharedString::from(m.name)).unwrap_or_else(|| id.to_string().into())
}

/// A usage row's model as Usage names it (raw ids once sat beside their names in the legend). `None` for a
/// harness placeholder (`<synthetic>`), which spends nothing. A catalogue model keeps its name ([`model_name`]); any
/// other id reads as a name ("claude-opus-4-8" is "Opus 4.8", "gpt-6.1-terra" is "GPT-6.1 Terra", a date suffix
/// dropped). An id with no version in it (a harness's own pass, "codex-auto-review") is [`super::usage::OTHER`].
pub fn usage_model(id: &str) -> Option<SharedString> {
    let id = id.trim();
    if id.is_empty() || id.starts_with('<') {
        return None;
    }
    let known = model_name(id);
    if nova_kit::catalog::model(&known).is_some() {
        return Some(known);
    }
    let bare = id.rsplit('/').next().unwrap_or(id);
    let bare = bare.strip_prefix("claude-").unwrap_or(bare);
    let mut parts: Vec<&str> = bare.split('-').filter(|p| !p.is_empty()).collect();
    // A release date ("20251001") is not part of the name.
    if parts.last().is_some_and(|p| p.len() == 8 && p.chars().all(|c| c.is_ascii_digit())) {
        parts.pop();
    }
    if !parts.iter().any(|p| p.chars().any(|c| c.is_ascii_digit())) {
        return Some(super::usage::OTHER.into());
    }
    let cap = |w: &str| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    let name = if parts[0].eq_ignore_ascii_case("gpt") {
        // "gpt-6.1-terra": GPT-<version> then the words.
        let version = parts.get(1).copied().unwrap_or_default();
        let rest: Vec<String> = parts.iter().skip(2).map(|w| cap(w)).collect();
        std::iter::once(format!("GPT-{version}")).chain(rest).collect::<Vec<_>>().join(" ")
    } else {
        // "opus-4-8": the family word, then the version's numbers joined with dots.
        let words: Vec<String> = parts.iter().take_while(|p| !p.chars().all(|c| c.is_ascii_digit() || c == '.')).map(|w| cap(w)).collect();
        let nums: Vec<&str> = parts.iter().skip(words.len()).copied().collect();
        let version = nums.join(".");
        if words.is_empty() { version } else { format!("{} {version}", words.join(" ")) }
    };
    let name = name.trim().to_string();
    Some(name.into())
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// A store time as a short date ("Nov 4").
pub fn date(ms: i64) -> String {
    nova_data::local_time(ms).map(|(_, mo, d, _, _)| format!("{} {d}", MONTHS[(mo.clamp(1, 12) - 1) as usize])).unwrap_or_default()
}

/// How long ago a store time was ("12m ago", "Yesterday").
pub fn since(ms: i64, now: i64) -> String {
    nova_kit::platform::ago(((now - ms).max(0) / 60_000) as u32)
}

/// How long something has waited, short: "now", "12m", "3h", "3d".
pub fn age(ms: i64, now: i64) -> String {
    match (now - ms).max(0) / 60_000 {
        0 => "now".into(),
        m @ 1..=59 => format!("{m}m"),
        m @ 60..=1439 => format!("{}h", m / 60),
        m => format!("{}d", m / 1440),
    }
}

/// A store time as a stamp: "Today 9:01", "Yesterday 9:00", "Nov 2, 9:00".
pub fn stamp(ms: i64, now: i64) -> String {
    let (Some(t), Some(n)) = (nova_data::local_time(ms), nova_data::local_time(now)) else { return String::new() };
    let day = |x: (i16, i8, i8, u32, u32)| jiff::civil::date(x.0, x.1, x.2);
    let days = day(n).since(day(t)).map(|s| s.get_days()).unwrap_or(2);
    let clock = nova_kit::platform::clock(t.3, t.4);
    match days {
        0 => format!("Today {clock}"),
        1 => format!("Yesterday {clock}"),
        _ => format!("{} {}, {clock}", MONTHS[(t.1.clamp(1, 12) - 1) as usize], t.2),
    }
}

/// A refusal as the person reads it.
pub fn say(e: &ApiError) -> String {
    e.message.clone()
}

/// Shows a failed action as an error toast: one plain line, a raw cause (SQL, an OS error) only in its hover detail.
pub fn fail(message: impl Into<String>, cx: &mut App) {
    let (line, detail) = nova_data::plain_error(&message.into());
    let t = nova_kit::overlays::Toast::error(line);
    nova_kit::overlays::toast(match detail {
        Some(d) => t.detail(d),
        None => t,
    }, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_topic_reloads_the_areas_it_changes() {
        assert_eq!(areas("waiting://changed"), [Area::Home]);
        assert_eq!(areas("factory://changed"), [Area::Home, Area::Factory]);
        assert_eq!(areas("automation://scheduler"), [Area::Automations]);
        assert_eq!(areas("peers://device_question"), [Area::Home], "636: a linked computer's question opened or closed");
        assert_eq!(areas("peers://ws_invite"), [Area::Home], "a friend's workspace invite came or was answered");
        assert_eq!(areas("routines://inbox"), [Area::Home], "a Pilot's held question was stored or settled");
        assert!(areas("thread://event").is_empty(), "a run's stream redraws nothing here");
        assert!(areas("peers://device_run").is_empty(), "nor a linked run's stream");
    }

    /// #686: Home and Automations draw a Pilot at its own lean and clock, as the sidebar does (`real::mark_of`):
    /// Scout leans +25 on the preset's phase, a Pilot of the person's takes its id's. Control: the raw look stands at -45.
    #[test]
    fn a_pilot_on_home_wears_its_own_lean_and_clock() {
        let t = |id: &str| -> Teammate { nova_data::serde_json::from_value(nova_data::serde_json::json!({ "id": id, "name": id, "agent": "claude" })).unwrap() };
        for id in ["scout", "atlas", "iris", "ada"] {
            let side = nova_kit::icons::drawn_spec(crate::real::mark_of(&t(id))).unwrap();
            assert_eq!(mate_of(&t(id)).spec, side, "{id} on Home as in the sidebar");
        }
        let scout = mate_of(&t("scout")).spec;
        let preset = nova_kit::marks::preset("scout").unwrap().spec;
        assert_eq!((scout.rest_deg(), scout.phase_ms()), (25.0, preset.phase_ms()), "Scout leans +25 on its phase");
        assert_eq!(spec_of(&t("scout")).rest_deg(), 0.0, "the control: the raw look stands at the brand's -45");
    }

    #[test]
    fn model_ids_read_as_the_catalog_spells_them() {
        assert_eq!(model_name("composer-2"), "Composer 2");
        assert_eq!(model_name("gpt-6-luna"), "GPT-6 Luna");
        assert_eq!(model_name("claude-sonnet-5-5"), "Sonnet 5.5");
        assert_eq!(model_name("my-model"), "my-model");
    }

    #[gpui::test]
    fn offscreen_area_defers_reload_until_opened_and_coalesces_bursts(cx: &mut gpui::TestAppContext) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static RUNS: AtomicUsize = AtomicUsize::new(0);
        fn bump(_: &mut App) {
            RUNS.fetch_add(1, Ordering::SeqCst);
        }
        RUNS.store(0, Ordering::SeqCst);
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(nova_data::testing::boot_temp("backend-lazy"), cx);
            listen(Area::Home, bump, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        for _ in 0..5 {
            api.events.emit("pilots://status", nova_data::serde_json::json!({}));
        }
        vcx.run_until_parked();
        assert_eq!(RUNS.load(Ordering::SeqCst), 0, "off-screen Home does not reload during chat pilot updates");
        vcx.update(|_, cx| flush_if_dirty(Area::Home, cx));
        assert_eq!(RUNS.load(Ordering::SeqCst), 1, "returning to Home flushes dirty state once");
        vcx.update(|_, cx| flush_if_dirty(Area::Home, cx));
        assert_eq!(RUNS.load(Ordering::SeqCst), 1, "subsequent reads do not reload again");
    }
}
