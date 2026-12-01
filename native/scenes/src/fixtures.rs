//! Fixture data copied from the reference screens (SCREENS.md "App frame"). The app runs on these
//! until the app services crate (slice 3) feeds it live data.

use nova_kit::icons::Mark;
use nova_kit::marks::{palette, Family, Logo, LogoContent, MarkSpec, Pattern, Weight};
use nova_kit::{shortcut, MarkState};
use nova_shell::{Channel, Dm, DmWho, Kind, NavItem, Route, Section, SidebarModel};

thread_local! {
    /// Direct rows a scene adds on top of the sample (394: the group chats, staged per render — each scene
    /// renders in a process of its own).
    static EXTRA_DIRECT: std::cell::RefCell<Vec<Dm>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The places a scene says were opened last, newest first, read by the next sidebar built.
    static RECENT: std::cell::RefCell<Vec<gpui::SharedString>> = const { std::cell::RefCell::new(Vec::new()) };
    /// 526: the first run right after onboarding: no channels, and Direct holds only the first Pilot.
    static FIRST_RUN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// 636: the Home count a scene stages when its Needs you lists other than the reference's two.
    static HOME_COUNT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    /// A scene's Home glyph candidates, one Home row each in place of the nav.
    static HOME_GLYPHS: std::cell::Cell<Option<&'static [&'static str]>> = const { std::cell::Cell::new(None) };
    /// 1236: a scene of the compact sidebar (Settings > General, which a scene never reads).
    static COMPACT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A scene's rows per section (Settings > General, which a scene never reads).
    static ROWS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    /// Walk r6 live states (102d, 102f, 102g, 102l): the state Lead's row shows.
    static LEAD_LIVE: std::cell::Cell<Option<MarkState>> = const { std::cell::Cell::new(None) };
}

/// Stages Lead's sidebar row in `state` for the next sidebar the fixtures build (read once, so the scene after it is not
/// staged). It leaves the clock alone: a shot holds its own, and a test that only reads the scene's route keeps its.
pub fn stage_lead_live(state: MarkState) {
    LEAD_LIVE.with(|c| c.set(Some(state)));
}

/// The rows per section a scene staged, if any.
pub fn rows_staged() -> Option<usize> {
    ROWS.with(std::cell::Cell::get)
}

/// Stages the compact sidebar for this render (1236).
pub fn stage_compact() {
    COMPACT.with(|c| c.set(true));
}

/// Whether a scene staged the compact sidebar.
pub fn compact_staged() -> bool {
    COMPACT.with(std::cell::Cell::get)
}

/// 1236 and 1239: Direct rows with something new: a Pilot's unread reply as its last line, a person online with
/// what they are doing, and one away.
pub fn stage_direct_activity() {
    use nova_shell::Presence;
    let person = |name: &str, initials: &str, fill, status: &str, presence| Dm {
        key: name.into(),
        who: DmWho::Person { initials: initials.into(), fill },
        name: name.into(),
        status: status.into(),
        working: false,
        live: MarkState::Idle,
        unread: None,
        presence: Some(presence),
        latest: None,
    };
    EXTRA_DIRECT.with(|d| {
        *d.borrow_mut() = vec![
            Dm {
                key: "Reviewer".into(),
                who: DmWho::Pilot(Mark::Reviewer),
                name: "Reviewer".into(),
                status: "Found three flaky tests in the login suite".into(),
                working: false,
                live: MarkState::Idle,
                unread: Some(2),
                presence: None,
                latest: Some("Found three flaky tests in the login suite".into()),
            },
            person("Bo Lane", "BL", crate::people::fill("Bo Lane"), "Reviewing PR", Presence::Online),
            person("Kai Ito", "KI", crate::people::fill("Kai Ito"), "Away", Presence::Away),
        ]
    });
}

/// The places opened last: a chat and a coding thread that the Threads fold hides (three rows a section, a choice
/// Settings offers), and `site-launch`, which Channels shows. The sidebar draws no Recent block for them.
pub fn stage_recent() {
    RECENT.with(|r| *r.borrow_mut() = vec!["refund-faq".into(), "site-launch".into(), "onboarding-copy".into()]);
    ROWS.with(|r| r.set(Some(3)));
}

fn with_recent(mut m: SidebarModel) -> SidebarModel {
    m.recent = RECENT.with(|r| std::mem::take(&mut *r.borrow_mut()));
    if m.recent.is_empty() {
        return m;
    }
    if let Some(threads) = m.sections.iter_mut().find(|s| s.title.as_ref() == nova_shell::sidebar::THREADS) {
        threads.channels.push(Channel { key: "refund-faq".into(), name: "Refund FAQ".into(), kind: Kind::Chat, ..Default::default() });
        threads.channels.push(Channel {
            key: "onboarding-copy".into(),
            name: "Onboarding copy".into(),
            kind: Kind::Code,
            project: Some("Mobile app".into()),
            tile: crate::project::tile_at(Some(SAMPLE_APP_FOLDER), &[]),
            ..Default::default()
        });
    }
    m
}

/// The sidebar's Mission Control count (1048: Needs you lives there) for a scene whose Needs you lists `n`; the next
/// sidebar built takes it.
pub fn stage_home_count(n: usize) {
    HOME_COUNT.with(|c| c.set(Some(n)));
}

/// The first Pilot onboarding makes (526): its name and the welcome's mark (`marks::spec::presets()[0]`).
pub const FIRST_PILOT: (&str, Mark) = ("Pilot", Mark::Lead);

/// Stages the first run (526): the sidebar shows no sample channels and only the first Pilot under Direct.
pub fn stage_first_run() {
    FIRST_RUN.with(|f| f.set(true));
}

/// The sample group chats (394): Direct rows for "focus room" (the person and its Pilots) and "launch
/// crew" (people and bots), each a stacked face of its members.
pub fn stage_group_chats() {
    use nova_kit::overlays::Lead;
    EXTRA_DIRECT.with(|d| {
        *d.borrow_mut() = vec![
            Dm {
                key: "group-solo".into(),
                who: DmWho::Group(vec![Lead::Avatar("JL".into(), crate::people::fill(crate::people::ME)), Lead::Mark(Mark::Lead), Lead::Mark(Mark::Scout)]),
                name: "focus room".into(),
                status: "1 person, 2 Pilots".into(),
                working: false,
                live: MarkState::Idle,
                unread: None,
                presence: None,
                latest: None,
            },
            Dm {
                key: "group-team".into(),
                who: DmWho::Group(vec![Lead::Avatar("PS".into(), crate::people::fill("Priya Shah")), Lead::Avatar("AK".into(), crate::people::fill("Alex Kim")), Lead::Mark(Mark::Shipper)]),
                name: "Launch crew".into(),
                status: "3 people, 2 Pilots, 1 agent".into(),
                working: false,
                live: MarkState::Idle,
                unread: None,
                presence: None,
                latest: None,
            },
            Dm {
                key: "group-pilots".into(),
                who: DmWho::Group(vec![Lead::Avatar("JL".into(), crate::people::fill(crate::people::ME)), Lead::Mark(Mark::Lead), Lead::Mark(Mark::Scout)]),
                name: "pilots".into(),
                status: "1 person, 6 Pilots".into(),
                working: false,
                live: MarkState::Idle,
                unread: None,
                presence: None,
                latest: None,
            },
        ]
    });
}

/// The sample's two project folders, as Settings > Workspaces lists them; the sample's coding threads wear their tiles,
/// so one project wears one tile everywhere (plan section 14).
pub const SAMPLE_SITE_FOLDER: &str = "~/Code/website";
pub const SAMPLE_APP_FOLDER: &str = "~/Code/mobile-app";

/// The tile of the sample coding thread `key`, read off the sample sidebar's own row (so a row and its pill agree).
pub fn sample_tile(key: &str) -> Option<nova_kit::project_tile::ProjectTile> {
    sample_sidebar().sections.into_iter().flat_map(|s| s.channels).find(|c| c.key.as_ref() == key).and_then(|c| c.tile)
}

pub fn sidebar() -> SidebarModel {
    if FIRST_RUN.with(|f| f.get()) {
        let (name, mark) = FIRST_PILOT;
        let mut m = sample_sidebar();
        m.nav.iter_mut().for_each(|n| n.meta = n.meta.take().filter(|_| matches!(n.route, Route::NewThread | Route::Search(_))));
        m.sections.clear();
        m.direct = vec![Dm { key: name.into(), who: DmWho::Pilot(mark), name: name.into(), status: "Idle".into(), working: false, live: MarkState::Idle, unread: None, presence: None, latest: None }];
        return with_recent(m);
    }
    let mut m = sample_sidebar();
    if let Some(glyphs) = HOME_GLYPHS.with(|g| g.get()) {
        m.nav = glyphs.iter().map(|g| NavItem { icon: g, label: "Home".into(), meta: Some((*g).into()), route: Route::Home }).collect();
    }
    with_recent(m)
}

/// The Home icon candidates (owner, Nov 29 20:25: "the house icon looks the same old as anything else... doesn't look
/// very intuitive"): the next sidebar built lists one Home row per glyph, each named at its end.
pub fn stage_home_glyphs(glyphs: &'static [&'static str]) {
    HOME_GLYPHS.with(|g| g.set(Some(glyphs)));
}

/// A sample row's latest activity `min` minutes ago, so its time reads the same band in every shot.
fn ago(min: i64) -> Option<i64> {
    Some(nova_shell::sidebar::now_ms() - min * 60_000)
}

/// The sample's oldest row's activity, a fixed day (Oct 3 2026, noon UTC): its time reads as a date.
pub const OLD_ROW_AT: i64 = 1_791_028_800_000;

pub fn sample_sidebar() -> SidebarModel {
    let lead = LEAD_LIVE.with(std::cell::Cell::take);
    SidebarModel {
        workspace: "Harbor".into(),
        // The reference tile: graphite, two bold bars on the diagonal (flat fill, no gradient).
        logo: Logo {
            content: LogoContent::Mark(MarkSpec::new(Family::Lines, 2, -45.0, 0x4e41d).pattern(Pattern::Even).weight(Weight::Bold)),
            swatch: palette::GRAPHITE,
        },
        nav: vec![
            NavItem { icon: "plus", label: "New".into(), meta: Some(shortcut("cmd-n")), route: Route::NewThread },
            // Owner, Nov 27 (Reason's sidebar): Search is a row under New; it opens search, as Cmd+Shift+K does.
            NavItem { icon: "search", label: "Search".into(), meta: Some(shortcut("cmd-shift-k")), route: Route::Search(gpui::SharedString::default()) },
            // 636 contract: the count is the scene's own Needs you list's (none can disagree); none when it is empty. Home
            // holds Needs you (docs/sidebar-clean-plan.md slice 1), so the count lights Home's row.
            NavItem { icon: nova_shell::sidebar::HOME_ICON, label: "Home".into(), meta: HOME_COUNT.with(|c| c.take()).map_or(Some("2".into()), |n| (n > 0).then(|| n.to_string().into())), route: Route::Home },
            // docs/sidebar-clean-plan.md slice 3: the nav is New and Home.
        ],
        // BRAND 10: channels in one flat list, each saying its project; threads in one flat list, newest first. A
        // coding thread a channel started lists in Threads, never under the channel.
        sections: vec![
            Section {
                title: nova_shell::sidebar::CHANNELS.into(),
                channels: vec![
                    Channel { key: "site-launch".into(), name: "site-launch".into(), live: true, project: Some("Website launch".into()), line: Some("Working".into()), active_at: ago(0), ..Default::default() },
                    Channel { key: "launch-film".into(), name: "launch-film".into(), unread: Some(1), mentions: Some(1), project: Some("Website launch".into()), line: Some("Cut two is up for review".into()), active_at: ago(5), ..Default::default() },
                    Channel { key: "factory-rules".into(), name: "factory-rules".into(), needs: true, project: Some("Mobile app".into()), line: Some("Approve the new lint rule before I merge it?".into()), active_at: ago(2 * 60), ..Default::default() },
                    Channel { key: "release-notes".into(), name: "release-notes".into(), failed: true, project: Some("Mobile app".into()), line: Some("The changelog build stopped on its last step".into()), active_at: ago(3 * 24 * 60), ..Default::default() },
                ],
            },
            Section {
                title: nova_shell::sidebar::THREADS.into(),
                channels: vec![
                    Channel {
                        key: "signup-form".into(),
                        name: "Signup form".into(),
                        live: true,
                        kind: Kind::Code,
                        project: Some("Website launch".into()),
                        line: Some(format!("feat/signup-form{}+30 \u{2212}5", nova_kit::typeface::SEP).into()),
                        from: Some("site-launch".into()),
                        tile: crate::project::tile_at(Some(SAMPLE_SITE_FOLDER), &[]),
                        active_at: ago(0),
                        ..Default::default()
                    },
                    // A chat on the linked PC: it wears that computer's icon.
                    Channel { key: "launch-email".into(), name: "Launch email".into(), kind: Kind::Chat, line: Some("Draft ready".into()), place: Some("monitor"), active_at: Some(OLD_ROW_AT), ..Default::default() },
                    Channel { key: "release-checklist".into(), name: "Release checklist".into(), kind: Kind::Cloud, project: Some("Mobile app".into()), line: Some("PR ready".into()), tile: crate::project::tile_at(Some(SAMPLE_APP_FOLDER), &[]), active_at: ago(25), ..Default::default() },
                ],
            },
        ],
        direct: {
            let mut rows = vec![
                Dm { key: "Lead".into(), who: DmWho::Pilot(Mark::Lead), name: "Lead".into(), status: "Building the launch page".into(), working: lead.is_none_or(|s| matches!(s, MarkState::Thinking | MarkState::Searching | MarkState::Reading | MarkState::Writing | MarkState::Working)), live: lead.unwrap_or(MarkState::from_status("working")), unread: None, presence: None, latest: Some("Sources for the launch page are in the doc".into()) },
                Dm { key: "Scout".into(), who: DmWho::Pilot(Mark::Scout), name: "Scout".into(), status: "Watching 2".into(), working: false, live: MarkState::from_status("watching"), unread: None, presence: None, latest: Some("Two competitor launches".into()) },
                Dm { key: "Shipper".into(), who: DmWho::Pilot(Mark::Shipper), name: "Shipper".into(), status: "Done".into(), working: false, live: MarkState::from_status("done"), unread: None, presence: None, latest: Some("Done, 2m ago".into()) },
                Dm {
                    key: "Priya Shah".into(),
                    who: DmWho::Person { initials: "PS".into(), fill: crate::people::fill("Priya Shah") },
                    name: "Priya Shah".into(),
                    status: "Away".into(),
                    working: false,
                    live: MarkState::Idle,
                    unread: None,
                    // Away has one look (review LOW 8): the ring, beside the word.
                    presence: Some(nova_shell::Presence::Away),
                    latest: None,
                },
                // Walk-r2 lane L, owner's third walk (Nov 28: "I haven't seen any people DMs ... and group chats"): a
                // second person and a group chat, so People reads as a section of its own.
                Dm {
                    key: "Alex Kim".into(),
                    who: DmWho::Person { initials: "AK".into(), fill: crate::people::fill("Alex Kim") },
                    name: "Alex Kim".into(),
                    status: "Can you look at the launch copy?".into(),
                    working: false,
                    live: MarkState::Idle,
                    unread: None,
                    presence: None,
                    latest: Some("Can you look at the launch copy?".into()),
                },
                Dm {
                    key: "group-launch".into(),
                    who: DmWho::Group(vec![nova_kit::overlays::Lead::Avatar("PS".into(), crate::people::fill("Priya Shah")), nova_kit::overlays::Lead::Avatar("AK".into(), crate::people::fill("Alex Kim")), nova_kit::overlays::Lead::Mark(Mark::Lead)]),
                    name: "Launch crew".into(),
                    status: "2 people, 1 Pilot".into(),
                    working: false,
                    live: MarkState::Idle,
                    unread: None,
                    presence: None,
                    latest: Some("Priya: copy is final".into()),
                },
            ];
            rows.extend(EXTRA_DIRECT.with(|d| std::mem::take(&mut *d.borrow_mut())));
            rows
        },
        // The signed-in person: the OS account's display name and initials (platform::me).
        user: {
            let me = nova_kit::platform::me();
            (me.initials.into(), me.name.into(), crate::people::fill(crate::people::ME))
        },
        small_pilots: false,
        show_marks: true,
        rows_per_section: nova_shell::sidebar::FOLD_AT,
        pinned: Vec::new(),
        direct_at: None,
        recent: Vec::new(),
        // A4: the sample accounts' shares — Work 38 used, the team key's bare track, Personal 62.
        usage: crate::pages::foundations::usage_corner::marks(&crate::pages::foundations::usage_corner::sample_providers()),
        // R2: the session under # site-launch (201) reads as Reason's session row: working, 3 files.
        sessions: vec![nova_shell::Session { key: "signup-form".into(), status: Some(nova_shell::SessionStatus::Working), files: Some(3) }],
        settled: Vec::new(),
    }
}

/// The archive box's sample (owner, Nov 30 01:05: "She should definitely provide more information there"): finished
/// threads, the one settled last first, each with who ran it, where, how it ended and how many minutes ago it settled.
/// A settle scene adds the first few to the sample's Threads (`sidebar_menu::stage_archive`).
pub fn sample_settled() -> Vec<(Channel, nova_shell::sidebar::Settled, i64)> {
    use nova_kit::catalog::Provider;
    use nova_kit::overlays::Lead;
    use nova_shell::sidebar::{Ending, Settled};
    let (h, d) = (60, 24 * 60);
    let agent = |p: Provider| Some((Lead::Icon(p.icon()), p.product().into()));
    let pilot = |m: Mark, name: &'static str| Some((Lead::Mark(m), name.into()));
    // (key, title, kind, who ran it, its computer when not this one, branch, how it ended, minutes ago)
    #[allow(clippy::type_complexity)]
    let rows: [(&str, &str, Kind, Option<(Lead, gpui::SharedString)>, Option<&str>, Option<&str>, Option<Ending>, i64); 12] = [
        ("arch-login-redirect", "Fix the login redirect", Kind::Code, agent(Provider::Anthropic), None, Some("fix/login-redirect"), Some(Ending::Merged), 2 * h),
        ("arch-landing-copy", "Landing page copy", Kind::Chat, pilot(Mark::Lead, "Lead"), None, None, Some(Ending::Draft), 5 * h),
        ("arch-hosting-plans", "Compare hosting plans", Kind::Chat, pilot(Mark::Scout, "Scout"), None, None, Some(Ending::Stopped), d + 2 * h),
        ("arch-build-tools", "Upgrade the build tools", Kind::Code, agent(Provider::OpenAI), None, Some("chore/build-tools"), Some(Ending::PrOpen), 2 * d),
        ("arch-onboarding-mail", "Onboarding email series", Kind::Chat, pilot(Mark::Lead, "Lead"), None, None, None, 2 * d + 3 * h),
        ("arch-checkout-test", "Flaky checkout test", Kind::Cloud, agent(Provider::Anthropic), None, Some("fix/checkout-test"), Some(Ending::Failed), 3 * d),
        ("arch-release-24", "Release 2.4 checklist", Kind::Cloud, pilot(Mark::Shipper, "Shipper"), None, Some("release/2.4"), Some(Ending::Merged), 3 * d + 5 * h),
        ("arch-dark-contrast", "Dark mode contrast", Kind::Code, agent(Provider::Anthropic), None, Some("fix/dark-contrast"), Some(Ending::Merged), 4 * d),
        ("arch-search-notes", "Search ranking notes", Kind::Chat, pilot(Mark::Scout, "Scout"), None, None, None, 5 * d),
        ("arch-upload-limits", "Image upload limits", Kind::Code, agent(Provider::OpenAI), None, Some("feat/upload-limits"), Some(Ending::Closed), 6 * d),
        ("arch-weekly-metrics", "Weekly metrics report", Kind::Chat, pilot(Mark::Lead, "Lead"), None, None, Some(Ending::Stopped), 8 * d),
        ("arch-cache-headers", "Cache headers", Kind::Code, agent(Provider::Anthropic), Some("Studio"), Some("perf/cache-headers"), Some(Ending::Merged), 9 * d),
    ];
    rows.into_iter()
        .map(|(key, name, kind, by, computer, branch, end, ago)| {
            let ch = Channel { key: key.into(), name: name.into(), kind, ..Default::default() };
            (ch, Settled { key: key.into(), by, computer: computer.map(Into::into), branch: branch.map(Into::into), end }, ago)
        })
        .collect()
}

/// The pilot a DM route talks to, for its mark and composer placeholder.
pub fn pilot(name: &str) -> Option<Mark> {
    match name {
        "Lead" => Some(Mark::Lead),
        "Scout" => Some(Mark::Scout),
        "Shipper" => Some(Mark::Shipper),
        "Reviewer" => Some(Mark::Reviewer),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    /// 201 and i-final-archive: the samples' meta lines read "feat/signup-form, +30 -5" and "This
    /// computer, fix/login-redirect". Every coding or cloud thread's line, and every settled thread's place, is parted by
    /// SEP, which the row draws as a gap; none joins with a comma.
    #[test]
    fn the_samples_meta_lines_are_parted_by_sep_never_a_comma() {
        use nova_kit::typeface::SEP;
        let m = super::sidebar();
        let lines: Vec<String> = m.sections.iter().flat_map(|s| &s.channels).filter(|c| c.kind.is_code()).filter_map(|c| c.line.as_ref().map(ToString::to_string)).collect();
        let places: Vec<String> = super::sample_settled().iter().map(|(c, s, _)| nova_shell::sidebar::settled_where(c, Some(s))).collect();
        assert!(lines.iter().any(|l| l.contains(SEP)) && places.iter().any(|l| l.contains(SEP)), "control: some line has parts: {lines:?} {places:?}");
        for l in lines.iter().chain(&places) {
            assert!(!l.contains(", "), "a comma join: {l:?}");
        }
        assert!(lines.contains(&format!("feat/signup-form{SEP}+30 \u{2212}5")), "{lines:?}");
    }

    /// A staged Lead state is the next sidebar's only, and staging leaves a running clock running.
    #[test]
    fn a_staged_lead_state_is_read_once_and_never_pins_a_running_clock() {
        use nova_kit::MarkState;
        let lead = |m: &nova_shell::SidebarModel| m.direct.iter().find(|d| d.key.as_ref() == "Lead").map(|d| d.live);
        nova_kit::motion::set_virtual_now(None);
        super::stage_lead_live(MarkState::Asleep);
        assert!(!nova_kit::motion::fixed_clock(), "a running clock stays running");
        assert_eq!(lead(&super::sample_sidebar()), Some(MarkState::Asleep), "the staged sidebar shows it");
        assert_ne!(lead(&super::sample_sidebar()), Some(MarkState::Asleep), "the next sidebar is not staged");
    }

    /// String literals in `src` (plain and raw), with their line numbers.
    fn literals(src: &str) -> Vec<(usize, String)> {
        let (b, mut out, mut i) = (src.as_bytes(), Vec::new(), 0);
        while i < b.len() {
            if b[i] == b'"' {
                let start = i;
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                out.push((src[..start].matches('\n').count() + 1, src[start..(i + 1).min(src.len())].to_string()));
            }
            i += 1;
        }
        out
    }

    fn rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                rs_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    fn rail_rows(tag: &str) -> Vec<(String, &'static str)> {
        let api = nova_data::testing::boot_temp(tag).api;
        let mut rows = Vec::new();
        for m in [super::sidebar(), crate::real::sidebar(&api)] {
            rows.extend(m.nav.iter().map(|n| (n.label.to_string(), n.icon)));
        }
        rows
    }

    /// Owner, Nov 6: the Factory is Mission Control wherever a person reads its name. The rail's rows (sample and store)
    /// and every string literal in the scenes are derived, so a new "Factory" on screen fails here.
    #[test]
    fn no_visible_text_calls_the_page_factory() {
        let word = concat!("Fact", "ory");
        let planted = literals(&format!("let a = \"Filed in {word}\";"));
        assert!(planted.iter().any(|(_, l)| l.contains(word)), "the scan finds a planted word");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        rs_files(&root.join("src"), &mut files);
        rs_files(&root.join("tests"), &mut files);
        let mut hits = Vec::new();
        for f in &files {
            let src = std::fs::read_to_string(f).unwrap();
            for (line, lit) in literals(&src) {
                if lit.contains(word) && !src.lines().nth(line - 1).unwrap().trim_start().starts_with("//") {
                    hits.push(format!("{}:{line}: {lit}", f.display()));
                }
            }
        }
        assert!(hits.is_empty(), "visible text still says {word}:\n{}", hits.join("\n"));
        let labels: Vec<String> = rail_rows("rail-labels").into_iter().map(|r| r.0).collect();
        // Contract change (docs/sidebar-clean-plan.md slice 3): the rails are New and Home; Mission Control has no row.
        // Contract change (owner, Nov 27: Reason's sidebar): Search is a row under New on both rails.
        assert_eq!(labels, ["New", "Search", "Home", "New", "Search", "Home"], "both rails, sample and store, are New, Search and Home: {labels:?}");
    }

    /// Owner, Nov 6: the rail's icons are one thin-line set. Every glyph the rail draws (its nav rows, the search button,
    /// the settings cog) is a 16 box line icon at stroke 1.5 with round caps and joins and nothing filled, and each row
    /// draws its own glyph.
    #[test]
    fn the_rails_icons_are_one_thin_line_set() {
        use gpui::AssetSource;
        let mut names: Vec<&str> = rail_rows("rail-glyphs").into_iter().map(|r| r.1).collect();
        names.extend(["search", "gear"]);
        names.sort();
        names.dedup();
        // Contract change (docs/sidebar-clean-plan.md slice 3): the nav is New and Home, each with its own glyph.
        assert!(names.contains(&"plus") && names.contains(&nova_shell::sidebar::HOME_ICON), "New and Home draw their own glyphs: {names:?}");
        // Owner, Nov 16 (Reason's finer lines): the whole rail draws the hairline 1.25 Mission Control set, strokes
        // only. A5 re-gridded the masters to 20 — `path_at(16)` returns the same master, so the box check is 20 now.
        let head = |w: &str| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\" viewBox=\"0 0 20 20\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"{w}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">");
        let mut bodies = Vec::new();
        for n in &names {
            let p = nova_kit::icons::path_at(n, 16.).unwrap_or_else(|| panic!("{n}: not drawn"));
            let s = String::from_utf8(nova_kit::assets::Assets.load(p).unwrap().unwrap().to_vec()).unwrap();
            let want = "1.25";
            assert!(s.starts_with(&head(want)), "{n}: the rail's stroke, box and caps: {s}");
            assert!(s.matches("stroke-width=\"").count() == 1, "{n}: no re-weighted shapes");
            assert!(!s.contains("fill=\"currentColor\""), "{n}: no filled shapes");
            bodies.push(s);
        }
        let mut uniq = bodies.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), bodies.len(), "each rail row draws its own glyph");
    }
}
