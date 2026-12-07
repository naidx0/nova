//! The scene registry: each reference PNG id is a route on fixture data, a theme, a chrome and a
//! canvas size (the window interior: 1404 x 864, or taller for long sheets).

use nova_kit::units::{WINDOW_H, WINDOW_MIN_W, WINDOW_W};
/// J4: the narrow window the open sessions tray is checked at (its prompt fields give way before the titles).
const SESSIONS_NARROW_W: f32 = 820.0;
use gpui::{size, Pixels, Size};
use nova_kit::{u, Mode};
use nova_shell::{Chrome, Route};

use crate::SceneFlags;

pub struct Scene {
    /// The reference id without variant suffixes ("102").
    pub id: &'static str,
    pub name: &'static str,
    pub route: fn() -> Route,
    pub width: f32,
    pub height: f32,
    pub flags: SceneFlags,
    /// The (theme, chrome) variants a reference PNG exists for.
    pub variants: &'static [(Mode, Chrome)],
}

const MAC_LIGHT_DARK: &[(Mode, Chrome)] = &[(Mode::Light, Chrome::Mac), (Mode::Dark, Chrome::Mac)];
const ALL_FOUR: &[(Mode, Chrome)] = &[
    (Mode::Light, Chrome::Mac),
    (Mode::Dark, Chrome::Mac),
    (Mode::Light, Chrome::Win),
    (Mode::Dark, Chrome::Win),
];

/// A chat scene: the route with its reference moment staged first (see `crate::chat::stage`).
macro_rules! chat_scene {
    ($id:literal, $name:literal, $moment:ident, $route:expr) => {
        Scene {
            id: $id,
            name: $name,
            route: || {
                crate::chat::stage(crate::chat::Moment::$moment);
                $route
            },
            width: WINDOW_W,
            height: WINDOW_H,
            flags: SceneFlags { link_card: false },
            variants: MAC_LIGHT_DARK,
        }
    };
}

/// 102i's draft with the composer showing its chip in a staged state: the caret after it, or the chip selected.
macro_rules! draft_scene {
    ($id:literal, $name:literal, $stage:ident) => {
        Scene {
            id: $id,
            name: $name,
            route: || {
                crate::chat::stage(crate::chat::Moment::Inline102i);
                crate::chat::refs::stage_draft(crate::chat::refs::DraftStage::$stage);
                Route::Channel("site-launch".into())
            },
            width: WINDOW_W,
            height: WINDOW_H,
            flags: SceneFlags { link_card: false },
            variants: MAC_LIGHT_DARK,
        }
    };
}

/// The smallest window the app opens at: its `window_min_size` height (native/app/src/main.rs).
const OB_MIN_H: f32 = 480.0;

/// A window too narrow for the run card beside the chat: its rail stands instead.
const OB_NARROW_W: f32 = 900.0;

/// The sample coding thread with its side panel's card held open on Changes; short of room, beside the column.
fn column_held() -> Route {
    crate::chat::stage(crate::chat::Moment::Thread102);
    let r = crate::pages::surfaces::scene_route("changes");
    crate::chat::obs::stage(Some(crate::chat::obs::Stage::default()));
    crate::chat::side_list::hold(Some("changes"));
    r
}

/// A coding thread's run card on the sample coding thread: the sample, where it stands, put away
/// or open, and a held tooltip, staged after `scene_route` (which puts every other coding scene on the defaults).
macro_rules! ob_scene {
    ($id:literal, $name:literal, $sample:ident, $placement:ident, $minimized:literal, $open:literal, $tip:expr, $w:expr, $h:expr) => {
        ob_scene!($id, $name, $sample, $placement, $minimized, $open, $tip, $w, $h, scrolled: false)
    };
    ($id:literal, $name:literal, $sample:ident, $placement:ident, $minimized:literal, $open:literal, $tip:expr, $w:expr, $h:expr, scrolled: $scrolled:literal) => {
        Scene {
            id: $id,
            name: $name,
            route: || {
                use crate::chat::obs;
                crate::chat::stage(crate::chat::Moment::Thread102);
                let r = crate::pages::surfaces::scene_route("changes");
                obs::stage(Some(obs::Stage { sample: obs::Sample::$sample, placement: obs::Placement::$placement, minimized: $minimized, open: $open, tip: $tip, scrolled: $scrolled }));
                r
            },
            width: $w,
            height: $h,
            flags: SceneFlags { link_card: false },
            variants: MAC_LIGHT_DARK,
        }
    };
}

pub const SCENES: &[Scene] = &[
    Scene {
        id: "001",
        name: "marks-and-tokens",
        route: || Route::Tokens,
        width: WINDOW_W,
        height: 4349.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "002",
        name: "popovers",
        route: || Route::Foundation("002"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "003",
        name: "pilot-states",
        route: || Route::Foundation("003"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The Pilot shapes sheet: the twelve shapes, their states and a sidebar strip.
    Scene {
        id: "003c",
        name: "pilot-shape-candidates",
        route: || Route::Foundation("003c"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "004",
        name: "toasts",
        route: || Route::Foundation("004"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "005",
        name: "empty-states",
        route: || Route::Foundation("005"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "006",
        name: "command-palette",
        route: || Route::Foundation("006"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "007",
        name: "search",
        route: || Route::Foundation("007"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Search before any typing: recent threads, Pilots, actions.
    Scene {
        id: "007e",
        name: "search-empty",
        route: || Route::Foundation("007e"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "008",
        name: "notifications",
        route: || Route::Foundation("008"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "009",
        name: "workspace-switcher",
        route: || Route::Foundation("009"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "010",
        name: "onboarding-welcome",
        route: || Route::Foundation("010"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "011",
        name: "onboarding-provider",
        route: || Route::Foundation("011"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "012",
        name: "onboarding-connect",
        route: || Route::Foundation("012"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "013",
        name: "model-selector",
        route: || Route::Foundation("013"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "101",
        name: "chat-empty",
        route: || {
            crate::chat::stage(crate::chat::Moment::Thread102);
            Route::NewThread
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "102",
        name: "channel-thread",
        route: || {
            crate::chat::stage(crate::chat::Moment::Thread102);
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: true },
        variants: ALL_FOUR,
    },
    chat_scene!(
        "102v",
        "doc-peek",
        Peek102,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "s1a",
        "thread-reply-panel",
        ThreadS1,
        Route::Channel("site-launch".into())
    ),
    chat_scene!("b10a", "model-chip", Picker10, crate::pages::surfaces::scene_route("changes")),
    chat_scene!("b10b", "model-menu-effort", Picker10Menu, crate::pages::surfaces::scene_route("changes")),
    // New's model menu in a 1000-wide window, the keys in its reasoning column (the scene once showed the effort
    // flyout flipped left of the menu; the levels are the menu's own column now).
    Scene {
        id: "b10e",
        name: "model-menu-effort-edge",
        route: || {
            crate::chat::stage(crate::chat::Moment::Picker10Edge);
            Route::NewThread
        },
        width: 1000.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    chat_scene!("b10c", "model-menu-pilot", Picker10Pilot, crate::pages::surfaces::scene_route("changes")),
    chat_scene!(
        "103",
        "channel-goal-queue",
        GoalQueue103,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "104",
        "chat-handoff",
        Handoff104,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "104d",
        "channel-details",
        Details104d,
        Route::Channel("site-launch".into())
    ),
    chat_scene!("105", "dm-thinking", Thinking105, Route::Dm("Lead".into())),
    chat_scene!("106", "dm-question", Question106, Route::Dm("Lead".into())),
    chat_scene!(
        "1243",
        "chat-decline-hint",
        Decline1243,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "1243b",
        "chat-declined-by-typing",
        Declined1243b,
        Route::Channel("site-launch".into())
    ),
    chat_scene!("107", "dm-status", Settings107, Route::Dm("Lead".into())),
    chat_scene!("107d", "dm-details", Details107d, Route::Dm("Lead".into())),
    // Focus mode, after Reason's (demo.reasonmachines.com): the sidebar and Details closed
    // (Cmd+. or the sidebar button), the thread, its top bar and the chat box left. The 105 DM.
    Scene {
        id: "105x",
        name: "dm-focus-mode",
        route: || {
            crate::chat::stage(crate::chat::Moment::Thinking105);
            crate::Nova::stage_focus(Route::Dm("Lead".into()));
            Route::Dm("Lead".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    chat_scene!("221", "dm-page", PagePanel221, Route::Dm("Lead".into())),
    chat_scene!("222", "dm-panes", Panes222, Route::Dm("Lead".into())),
    chat_scene!("223", "dm-board", Board223, Route::Dm("Lead".into())),
    // 687: the Pilot's status card at the app's least window (720 x 480): hung from its face, inside the window.
    Scene {
        id: "107m",
        name: "dm-status-min-window",
        route: || {
            crate::chat::stage(crate::chat::Moment::Settings107);
            Route::Dm("Lead".into())
        },
        width: 720.0,
        height: 480.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    chat_scene!("108", "dm-brain-query", Brain108, Route::Dm("Lead".into())),
    chat_scene!("109", "chat-voice", Voice109, Route::Dm("Lead".into())),
    chat_scene!("109c", "dm-shown-links", Shown109c, Route::Dm("Lead".into())),
    chat_scene!("109i", "dm-shown-trend", Shown109i, Route::Dm("Lead".into())),
    chat_scene!("109j", "dm-shown-compare", Shown109j, Route::Dm("Lead".into())),
    chat_scene!("109k", "dm-shown-rows", Shown109k, Route::Dm("Lead".into())),
    chat_scene!("109d", "dm-cards", Cards109d, Route::Dm("Lead".into())),
    chat_scene!("109f", "dm-form", Form109f, Route::Dm("Lead".into())),
    chat_scene!("109g", "dm-form-picks", Form109g, Route::Dm("Lead".into())),
    chat_scene!("109h", "dm-form-text", Form109h, Route::Dm("Lead".into())),
    chat_scene!(
        "110",
        "chat-screenshot-annotation",
        Screenshot110,
        Route::Dm("Lead".into())
    ),
    chat_scene!(
        "111",
        "chat-attachments",
        Attachments111,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "112-chat-search",
        "chat-search",
        Search112,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "112-chat-search-results",
        "chat-search-results",
        Search112,
        Route::Search("signup".into())
    ),
    chat_scene!(
        "113",
        "chat-error",
        Error113,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "113b",
        "chat-error-hover",
        ErrorHover113b,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "113r",
        "chat-error-retrying",
        ErrorRetry113r,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "113d",
        "chat-error-done",
        ErrorDone113d,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "114",
        "chat-rate-limit",
        RateLimit114,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "115",
        "chat-new-messages",
        NewMessages115,
        Route::Channel("site-launch".into())
    ),
    chat_scene!("116", "chat-demo-thread", Demo116, Route::Dm("demo".into())),
    chat_scene!(
        "116r",
        "chat-demo-reading",
        Demo116r,
        Route::Dm("demo".into())
    ),
    chat_scene!(
        "116a",
        "chat-demo-approval",
        Demo116a,
        Route::Dm("demo".into())
    ),
    chat_scene!(
        "102m",
        "chat-markdown",
        Markdown102m,
        Route::Channel("site-launch".into())
    ),
    chat_scene!("102fl", "chat-file-links", FileLinks102fl, Route::Channel("site-launch".into())),
    chat_scene!("102f3", "chat-files-three", Files102f3, Route::Channel("site-launch".into())),
    chat_scene!("102gr", "chat-guest-reply", GuestReply102gr, Route::Channel("site-launch".into())),
    chat_scene!("102f6", "chat-files-six", Files102f6, Route::Channel("site-launch".into())),
    chat_scene!("102x", "chat-review-15", Review102x, Route::Channel("site-launch".into())),
    chat_scene!("102ma", "chat-box-mention", Mention102ma, Route::Channel("site-launch".into())),
    chat_scene!("101p", "new-thread-people", People101p, Route::NewThread),
    chat_scene!("101k", "new-thread-code", Code101k, Route::NewThread),
    chat_scene!("101c", "new-thread-channel", Channel101c, Route::NewThread),
    chat_scene!("101rc", "new-thread-computers", Computers101rc, Route::NewThread),
    chat_scene!("101r", "new-thread-remote-folders", Remote101r, Route::NewThread),
    chat_scene!("101rb", "new-thread-remote-browse", RemoteBrowse101rb, Route::NewThread),
    chat_scene!(
        "101n",
        "new-thread-no-provider",
        NoProvider,
        Route::NewThread
    ),
    // 685: the same notice at the minimum window (the app's 720 x 480), where its line must wrap, not clip.
    Scene {
        id: "101nm",
        name: "new-thread-no-provider-min-window",
        route: || {
            crate::chat::stage(crate::chat::Moment::NoProvider);
            Route::NewThread
        },
        width: 720.0,
        height: 480.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    chat_scene!("105w", "dm-work-line", Work105w, Route::Dm("Lead".into())),
    chat_scene!("105o", "dm-work-open", Work105o, Route::Dm("Lead".into())),
    // The screenshots a browser or computer run took, under their steps in the transcript.
    chat_scene!("br4b", "shots-browser-folded", ShotsBrowser, Route::Dm("Lead".into())),
    chat_scene!("br4bo", "shots-browser-open", ShotsBrowserOpen, Route::Dm("Lead".into())),
    chat_scene!("br4c", "shots-computer-open", ShotsComputer, Route::Dm("Lead".into())),
    chat_scene!("105v", "dm-service-fallback", Service105v, Route::Dm("Lead".into())),
    chat_scene!("105vr", "dm-service-retrying", Service105vr, Route::Dm("Lead".into())),
    chat_scene!("105t", "dm-work-tools", Tools105t, Route::Dm("Lead".into())),
    chat_scene!("102e", "chat-channel-empty", Empty102e, Route::Channel("site-launch".into())),
    chat_scene!("1127", "dm-delegate-thread", Delegate1127, Route::Dm("Lead".into())),
    chat_scene!(
        "105l",
        "dm-leave-result",
        Leave105l,
        Route::Dm("Lead".into())
    ),
    chat_scene!(
        "105p",
        "dm-person",
        Person105p,
        Route::Dm("Priya Shah".into())
    ),
    chat_scene!("105h", "dm-hero", Hero105h, Route::Dm("Lead".into())),
    chat_scene!("105m", "dm-structured-reply", Reply105m, Route::Dm("Lead".into())),
    chat_scene!("105g", "dm-goal", Goal105g, Route::Dm("Lead".into())),
    // A file opens side by side within its channel, the chat kept on the left.
    chat_scene!(
        "214f",
        "channel-file-beside",
        File214f,
        Route::Surface(
            Box::new(Route::Channel("site-launch".into())),
            "file/docs/launch-plan.md".into()
        )
    ),
    // A Pilot's empty DM with its four cards, "Show Lead how" recording (Grok Bot's feature cards).
    Scene {
        id: "105c",
        name: "dm-bot-cards",
        route: || {
            crate::chat::stage(crate::chat::Moment::Hero105h);
            crate::chat::bot_cards::start_recording("Lead", 42);
            Route::Dm("Lead".into())
        },
        width: WINDOW_W,
        // Tall enough for the whole home, the recording chip included.
        height: 1100.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // 526: the first Pilot's DM right after onboarding: the first-run sidebar (only that Pilot under Direct),
    // its mark, name and "Runs on" the picked provider in the header, an empty thread, the composer focused.
    Scene {
        id: "105f",
        name: "first-pilot-dm",
        route: || {
            crate::chat::stage(crate::chat::Moment::FirstPilot);
            crate::fixtures::stage_first_run();
            Route::Dm(crate::fixtures::FIRST_PILOT.0.into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    chat_scene!(
        "106c",
        "chat-question-card",
        QuestionChannel106c,
        Route::Channel("site-launch".into())
    ),
    chat_scene!("106g", "chat-question-under-goal", QuestionGoal106g, Route::Channel("site-launch".into())),
    chat_scene!(
        "104r",
        "chat-reporter",
        Report104r,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "104a",
        "chat-peer-working",
        Working104a,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "104o",
        "chat-output-card",
        Output104o,
        Route::Channel("site-launch".into())
    ),
    chat_scene!("104g", "channel-reports", RoomReports104g, Route::Channel("site-launch".into())),
    chat_scene!("104w", "channel-pilot-working", RoomLive104w, Route::Channel("site-launch".into())),
    chat_scene!("105k", "dm-own-run", OwnRun105k, Route::Dm("Lead".into())),
    chat_scene!(
        "102a",
        "chat-agent-model-card",
        ModelCard102a,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102b",
        "chat-agent-call-card-claude",
        ModelCard102b,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102c",
        "chat-commands",
        Commands102c,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102t",
        "chat-plus-tools",
        Tools102t,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102ks",
        "chat-plus-skills",
        Skills102k,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102sl",
        "chat-slash",
        Slash102l,
        Route::Channel("site-launch".into())
    ),
    Scene {
        id: "102am",
        name: "chat-agent-mode-min-window",
        route: || {
            crate::chat::stage(crate::chat::Moment::AgentMode102am);
            Route::NewThread
        },
        width: WINDOW_MIN_W,
        height: OB_MIN_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "102ac",
        name: "chat-agent-commands",
        route: || {
            crate::chat::stage(crate::chat::Moment::AgentSlash102ac);
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    chat_scene!(
        "102s",
        "chat-status-compact",
        Status102s,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102h",
        "chat-header-more",
        More102h,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102p",
        "chat-member-list",
        Members102p,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102ad",
        "chat-add-menu",
        Add102ad,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102w",
        "chat-work-products",
        Products102w,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102r",
        "chat-reactions",
        Reactions102r,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102u",
        "chat-status-tooltip",
        StatusTip102u,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102i",
        "chat-inline-links",
        Inline102i,
        Route::Channel("site-launch".into())
    ),
    draft_scene!("102j", "chat-draft-chip-caret", Caret),
    draft_scene!("102k", "chat-draft-chip-selected", Selected),
    chat_scene!(
        "102y",
        "chat-reply",
        Reply102y,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102q",
        "chat-quote-selection",
        Quote102q,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102qm",
        "chat-quote-targets",
        Quote102m,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102sn",
        "chat-share-notice",
        Share102sn,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102sp",
        "chat-share-people",
        Share102sp,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102sm",
        "chat-share-line",
        Share102sm,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102so",
        "chat-share-person",
        Share102so,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102st",
        "chat-prompt-stash",
        Stash102st,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102se",
        "chat-scroll-to-end",
        ScrollEnd102se,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102tl",
        "chat-prompt-too-long",
        TooLong102tl,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102tt",
        "chat-thread-turns",
        Turns102tt,
        Route::Channel("launch-email".into())
    ),
    chat_scene!(
        "102mm",
        "chat-timeline-minimap",
        Minimap102mm,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "102n",
        "chat-thread-tools",
        Mcp102n,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "j4a",
        "channel-subthread-one",
        Sessions1,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "j4b",
        "channel-subthreads",
        Sessions3,
        Route::Channel("site-launch".into())
    ),
    chat_scene!(
        "j4c",
        "channel-subthreads-panel",
        Sessions3Open,
        Route::Channel("site-launch".into())
    ),
    Scene {
        id: "j4n",
        name: "channel-subthreads-panel-narrow",
        width: SESSIONS_NARROW_W,
        ..chat_scene!(
            "j4c",
            "channel-subthreads-panel",
            Sessions3Open,
            Route::Channel("site-launch".into())
        )
    },
    // J5: the @ list in a thread with three sessions: the Sessions group first, then Pilots, routines and plugins.
    Scene {
        id: "j5a",
        name: "mention-picker-sessions",
        route: || {
            crate::chat::stage(crate::chat::Moment::Sessions3);
            let rows = crate::chat::sessions::rows(&crate::chat::data::items_sessions(3));
            let list = crate::chat::sessions::mentions(&rows)
                .into_iter()
                .chain(crate::chat::refs::mention_picker_mixed_fixture())
                .collect();
            crate::chat::refs::stage_mentions(list, "@");
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    chat_scene!(
        "105r",
        "dm-no-reactions",
        Reactions105r,
        Route::Dm("Lead".into())
    ),
    // The @ list with the person's linked computers under Devices.
    Scene {
        id: "m-devices",
        name: "mention-picker-devices",
        route: || {
            crate::chat::stage(crate::chat::Moment::Inline102i);
            crate::chat::refs::stage_mentions(devices_at(), "@");
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The same list narrowed by typing: "@ma" finds the Studio Mac.
    Scene {
        id: "m-devices-typed",
        name: "mention-picker-devices-typed",
        route: || {
            crate::chat::stage(crate::chat::Moment::Inline102i);
            crate::chat::refs::stage_mentions(devices_at(), "@ma");
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // A link chat with the person's other computer, which could not read its own name.
    Scene {
        id: "p-link",
        name: "peer-link-chat",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::link_fixture());
            Route::Channel("peer:dev-aa11".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // 372: the @ picker on a shared handle — the bots first, provider and owner chips on the rows.
    Scene {
        id: "m01",
        name: "mention-picker-tie",
        route: || {
            crate::chat::stage(crate::chat::Moment::Inline102i);
            crate::chat::refs::stage_mentions(
                crate::chat::refs::mention_picker_fixture(),
                "@Riley",
            );
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Grok Bot's picker: one @ list for Pilots, routines and plugins.
    Scene {
        id: "m02",
        name: "mention-picker-mixed",
        route: || {
            crate::chat::stage(crate::chat::Moment::Inline102i);
            crate::chat::refs::stage_mentions(
                crate::chat::refs::mention_picker_mixed_fixture(),
                "@",
            );
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // 371: a peer chat's call card on a member-owned bot — provider logo, model, owner chip, "called by".
    Scene {
        id: "p01",
        name: "peer-call-card",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::call_card_fixture());
            Route::Channel("peer:c2".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // A shared chat hosted on this machine where people call agents: no Hosted here or member strip, each agent by
    // its display name, its work on the Worked for track.
    Scene {
        id: "p10",
        name: "peer-shared-hosted",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::agent_call_fixture());
            Route::Channel("peer:n7".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Instagram and X DMs: a people chat's runs of bubbles, and a group with a Pilot called in.
    Scene {
        id: "p05",
        name: "peer-dm",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::dm_fixture());
            Route::Channel("peer:c2".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // A message for a computer that is off: kept in its owner's mailbox, and a member's send waiting for its host.
    Scene {
        id: "p05k",
        name: "peer-dm-kept",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::kept_fixture());
            Route::Channel("peer:c2".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "p05w",
        name: "peer-dm-waiting",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::waiting_fixture());
            Route::Channel("peer:c2".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "p06",
        name: "peer-group",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::group_fixture());
            Route::Channel("peer:c2".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // A shared file, a guest's held prompt and a waiting approval: the peer chat's cards.
    Scene {
        id: "p07",
        name: "peer-cards",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::cards_fixture());
            Route::Channel("peer:c2".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // 684: the same chat's Contacts view — every roster member, who they called, who called them.
    Scene {
        id: "p02",
        name: "peer-contacts",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::contacts_fixture());
            crate::chat::peer::set_contacts("c2", true);
            Route::Channel("peer:c2".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The same page with Add people open: the friends and teammates who are not in the chat and not invited.
    Scene {
        id: "p02a",
        name: "peer-contacts-add",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::contacts_fixture());
            crate::chat::peer::set_contacts("c2", true);
            crate::chat::invite::stage(true);
            Route::Channel("peer:c2".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // 442: a peer://prompt_refused payload draws one plain refusal caption card.
    Scene {
        id: "peer-prompt-refused",
        name: "peer-prompt-refused",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::prompt_refused_fixture());
            Route::Channel("peer:c2".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // A group chat the person moved to their other computer, on the computer it left: one card says where it runs.
    Scene {
        id: "peer-moved-away",
        name: "peer-moved-away",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::moved_away_fixture());
            Route::Channel("peer:c2".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The same group chat while its move to the person's other computer waits on the team owner's computer.
    Scene {
        id: "peer-move-waiting",
        name: "peer-move-waiting",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::move_waiting_fixture());
            Route::Channel("peer:c2".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The same chat on a friend's computer once the owner moved it (`peer://host_moved`): it goes on.
    Scene {
        id: "peer-host-moved",
        name: "peer-host-moved",
        route: || {
            crate::chat::peer::stage(crate::chat::peer::host_moved_fixture());
            Route::Channel("peer:c2".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // 1234: the sidebar head's back and forward chevrons, back live (the history holds Home), forward dimmed.
    Scene {
        id: "h1234",
        name: "history-chevrons",
        route: || {
            crate::nova::stage_came_from(Route::Home);
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // 1236 and 1239: Direct rows with an unread Pilot reply as its last line, and people's presence; d1236c compact.
    Scene {
        id: "d1236",
        name: "direct-activity",
        route: || {
            crate::fixtures::stage_direct_activity();
            crate::fixtures::stage_recent();
            Route::Home
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "d1236c",
        name: "direct-activity-compact",
        route: || {
            crate::fixtures::stage_direct_activity();
            crate::fixtures::stage_recent();
            crate::fixtures::stage_compact();
            Route::Home
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The group chats (394): Direct chats of people and Pilots — g01 the person and its Pilots, g02
    // several people and the bots. The sidebar shows both under Direct.
    Scene {
        id: "g01",
        name: "group-solo",
        route: || {
            crate::chat::stage(crate::chat::Moment::GroupSolo);
            crate::fixtures::stage_group_chats();
            Route::Dm("group-solo".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "g02",
        name: "group-team",
        route: || {
            crate::chat::stage(crate::chat::Moment::GroupTeam);
            crate::fixtures::stage_group_chats();
            Route::Dm("group-team".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // g03 (686): six Pilots in one chat, each drawn in its own look and lean.
    Scene {
        id: "g03",
        name: "group-pilots",
        route: || {
            crate::chat::stage(crate::chat::Moment::GroupPilots);
            crate::fixtures::stage_group_chats();
            Route::Dm("group-pilots".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "102rh",
        name: "channel-replies-hover",
        route: || {
            crate::chat::stage(crate::chat::Moment::Thread102);
            crate::chat::items::stage_replies_hover(true);
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "102z",
        name: "sidebar-arranged",
        route: || {
            crate::pages::foundations::sidebar_menu::stage_arranged();
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: ALL_FOUR,
    },
    // Live states: Lead in the sidebar thinking, in a work turn, done and asleep, on the state engine.
    Scene {
        id: "102d",
        name: "sidebar-live-thinking",
        route: || {
            crate::fixtures::stage_lead_live(nova_kit::MarkState::Thinking);
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "102f",
        name: "sidebar-live-work-turn",
        route: || {
            crate::fixtures::stage_lead_live(nova_kit::MarkState::Working);
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "102g",
        name: "sidebar-live-done",
        route: || {
            crate::fixtures::stage_lead_live(nova_kit::MarkState::Done);
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "102l",
        name: "sidebar-live-asleep",
        route: || {
            crate::fixtures::stage_lead_live(nova_kit::MarkState::Asleep);
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "201",
        name: "coding-changes",
        route: || crate::pages::surfaces::scene_route("changes"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: ALL_FOUR,
    },
    // 201k: a coding thread's Ask tray, the first of four questions on the chat box.
    chat_scene!("201m", "coding-box-lines", Lines201m, crate::pages::surfaces::scene_route("changes")),
    chat_scene!("201d", "coding-details", Details201d, crate::pages::surfaces::scene_route("changes")),
    chat_scene!("201cw", "coding-context-warn", Warn201w, crate::pages::surfaces::scene_route("changes")),
    chat_scene!("201f", "coding-done", Done201f, crate::pages::surfaces::scene_route("changes")),
    chat_scene!("201lv", "coding-live-run", LiveRun201lv, crate::pages::surfaces::scene_route("changes")),
    chat_scene!("201lw", "coding-live-run-working", LiveWork201lw, crate::pages::surfaces::scene_route("changes")),
    chat_scene!("201ld", "coding-run-ended", RunDone201ld, crate::pages::surfaces::scene_route("changes")),
    chat_scene!("201lo", "coding-run-opened", RunOpen201lo, crate::pages::surfaces::scene_route("changes")),
    // Changing the agent mid-thread: the divider rows, the handed text opened, a failed handoff, and one while it sends.
    chat_scene!("201g", "coding-context-handoff", Handoff201g, crate::pages::surfaces::scene_route("changes")),
    chat_scene!("201go", "coding-context-handoff-open", HandoffOpen201go, crate::pages::surfaces::scene_route("changes")),
    chat_scene!("201gf", "coding-context-handoff-failed", HandoffFailed201gf, crate::pages::surfaces::scene_route("changes")),
    chat_scene!("201gp", "coding-context-handoff-live", HandoffLive201gp, crate::pages::surfaces::scene_route("changes")),
    chat_scene!("j4d", "channel-details-working", DetailsJ4d, Route::Channel("site-launch".into())),
    // A Pilot waiting on a sub-thread and the report that comes back, details folded. With the other
    // chat scenes: a registry walk stages each in turn, and the later staged pages keep their own.
    chat_scene!("230r", "sub-thread-report", Report230r, Route::Channel("site-launch".into())),
    // Where the chat and Details do not both fit, Details covers the chat from the right.
    Scene { id: "j4dn", name: "channel-details-narrow", width: 720.0, ..chat_scene!("j4d", "channel-details-working", DetailsJ4d, Route::Channel("site-launch".into())) },
    Scene {
        id: "201k",
        name: "coding-ask",
        route: || {
            crate::chat::stage(crate::chat::Moment::Ask201k);
            crate::pages::surfaces::scene_route("changes")
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "201w",
        name: "coding-runs-on",
        route: || crate::pages::surfaces::scene_route("changes/runs-on"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The coding thread's box, strip and column at a narrow and at a wide window (one foot, one column).
    Scene {
        id: "201n",
        name: "coding-narrow-window",
        route: || crate::pages::surfaces::scene_route("changes"),
        width: 1000.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "201x",
        name: "coding-wide-window",
        route: || crate::pages::surfaces::scene_route("changes"),
        width: 2000.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "201p",
        name: "coding-pr",
        route: || crate::pages::surfaces::scene_route("pr"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "201q",
        name: "coding-pr-conflicts",
        route: || crate::pages::surfaces::scene_route("pr/conflicts"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "201r",
        name: "coding-pr-checks-failing",
        route: || crate::pages::surfaces::scene_route("pr/failing"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "201v",
        name: "coding-pr-checks-running",
        route: || crate::pages::surfaces::scene_route("pr/running"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "201s",
        name: "coding-pr-changes-requested",
        route: || crate::pages::surfaces::scene_route("pr/review"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "201t",
        name: "coding-pr-draft",
        route: || crate::pages::surfaces::scene_route("pr/draft"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "201u",
        name: "coding-pr-merged",
        route: || crate::pages::surfaces::scene_route("pr/merged"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // An experiment (not for main until one is picked): the coding thread's run panel drafts. A, the
    // panel as Details; B, the line under the box and its card; C, the rail. Each at the reference window and the
    // smallest the app opens at, and with long names. Kept just before 202, whose `scene_route` stages them away.
    // The run card stands opened from its side panel's Context row.
    ob_scene!("ob-card", "run-card", Plain, Side, false, true, None, WINDOW_W, WINDOW_H),
    ob_scene!("ob-card-long", "run-card-long-names", Long, Side, false, true, None, WINDOW_W, WINDOW_H),
    ob_scene!("ob-card-many", "run-card-forty-prs-five-repos", Many, Side, false, true, None, WINDOW_W, WINDOW_H),
    ob_scene!("ob-card-many-end", "run-card-scrolled-to-usage", Many, Side, false, true, None, WINDOW_W, WINDOW_H, scrolled: true),
    ob_scene!("ob-card-idle", "run-card-nothing-running", Idle, Side, false, true, None, WINDOW_W, WINDOW_H),
    // The side panel minimised by the header's toggle: its column of icons at the thread's right.
    ob_scene!("ob-rail", "side-panel-minimised", Plain, Side, true, false, None, WINDOW_W, WINDOW_H),
    // The column lifted into its card under the pointer, Changes lit and More last.
    Scene {
        id: "ob-rail-hover",
        name: "side-panel-minimised-hovered",
        route: || {
            use crate::chat::obs;
            crate::chat::stage(crate::chat::Moment::Thread102);
            let r = crate::pages::surfaces::scene_route("changes");
            obs::stage(Some(obs::Stage { minimized: true, ..obs::Stage::default() }));
            crate::chat::side_list::hold(Some("changes"));
            r
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The column's card held open on Changes at a window too narrow for the rows, and at the smallest window: beside
    // the column, touching it, every icon in sight.
    Scene { id: "ob-narrow-hover", name: "side-panel-narrow-hovered", route: column_held, width: OB_NARROW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: MAC_LIGHT_DARK },
    Scene { id: "ob-min-hover", name: "side-panel-min-hovered", route: column_held, width: WINDOW_MIN_W, height: OB_MIN_H, flags: SceneFlags { link_card: false }, variants: MAC_LIGHT_DARK },
    // The side panel at rest: what the run card holds, one plain row each at the thread's right, everything running.
    ob_scene!("ob-side", "side-panel-at-rest", Plain, Side, false, false, None, WINDOW_W, WINDOW_H),
    // At rest with nothing running: no server, no sub-thread at work.
    ob_scene!("ob-side-idle", "side-panel-nothing-running", Idle, Side, false, false, None, WINDOW_W, WINDOW_H),
    // At rest with every name long and every meter full: nothing overlaps or runs past the panel.
    ob_scene!("ob-side-full", "side-panel-long-names-full-meters", Full, Side, false, false, None, WINDOW_W, WINDOW_H),
    // Context's bar under the pointer: the card lifted on Context, its count shown.
    Scene {
        id: "ob-side-tokens",
        name: "side-panel-context-count",
        route: || {
            use crate::chat::obs;
            crate::chat::stage(crate::chat::Moment::Thread102);
            let r = crate::pages::surfaces::scene_route("changes");
            obs::stage(Some(obs::Stage::default()));
            crate::chat::side_list::hold_tokens();
            r
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The same rows lifted into their card under the pointer, Changes lit and More last.
    Scene {
        id: "ob-side-hover",
        name: "side-panel-hovered",
        route: || {
            use crate::chat::obs;
            crate::chat::stage(crate::chat::Moment::Thread102);
            let r = crate::pages::surfaces::scene_route("changes");
            obs::stage(Some(obs::Stage::default()));
            crate::chat::side_list::hold(Some("changes"));
            r
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    ob_scene!("ob-narrow", "run-card-narrow-window", Plain, Side, false, false, None, OB_NARROW_W, WINDOW_H),
    ob_scene!("ob-min", "run-card-min-window", Plain, Side, false, false, None, WINDOW_MIN_W, OB_MIN_H),
    // The header's three buttons each name themselves; the + held on its "Add panel".
    ob_scene!("ob-header-tip", "header-add-panel-tooltip", Plain, Side, false, false, Some("hdr-panels"), WINDOW_W, WINDOW_H),
    // The header's + opens on the panels it lists, to choose which ones to add.
    Scene {
        id: "ob-panels",
        name: "panels-menu",
        route: || {
            use crate::chat::obs;
            crate::chat::stage(crate::chat::Moment::Thread102);
            let r = crate::pages::surfaces::scene_route("changes");
            obs::stage(Some(obs::Stage::default()));
            crate::pages::surfaces::panels::stage_open();
            r
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The Pilot's side pane holds the live browser: the Browser panel beside the chat, drawing a fake
    // browser's frames; a later lane feeds it the browser's screencast.
    Scene {
        id: "ob-browser",
        name: "panel-browser-stream",
        route: || {
            use crate::chat::obs;
            crate::chat::stage(crate::chat::Moment::Thread102);
            let r = crate::pages::surfaces::scene_route("browser");
            obs::stage(Some(obs::Stage::default()));
            crate::pages::surfaces::stream::stage_fake(&r);
            r
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The Browser panel's tabs: one (Lead's), three, eight cut to the strip's width (at the reference window and the
    // least one), a tab at rest under the pointer, and their list open.
    Scene {
        id: "ob-tabs-1",
        name: "panel-browser-one-tab",
        route: || crate::pages::surfaces::browser_tabs::scene(1, false),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "ob-tabs-3",
        name: "panel-browser-three-tabs",
        route: || crate::pages::surfaces::browser_tabs::scene(3, false),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "ob-tabs-8",
        name: "panel-browser-eight-tabs",
        route: || crate::pages::surfaces::browser_tabs::scene(8, false),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "ob-tabs-8-min",
        name: "panel-browser-eight-tabs-min-window",
        route: || crate::pages::surfaces::browser_tabs::scene(8, false),
        width: WINDOW_MIN_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "ob-tabs-hover",
        name: "panel-browser-tab-hover",
        route: || crate::pages::surfaces::browser_tabs::scene(8, false),
        width: WINDOW_MIN_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "ob-tabs-menu",
        name: "panel-browser-tabs-list",
        route: || crate::pages::surfaces::browser_tabs::scene(8, true),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    ob_scene!("ob-under","run-line-under-the-box", Plain, Under, false, false, None, WINDOW_W, WINDOW_H),
    ob_scene!("ob-under-open", "run-line-open", Plain, Under, false, true, None, WINDOW_W, WINDOW_H),
    ob_scene!("ob-under-tip", "run-line-tooltip", Plain, Under, false, false, Some("obs-line-lineage"), WINDOW_W, WINDOW_H),
    ob_scene!("ob-under-min", "run-line-min-window", Plain, Under, false, false, None, WINDOW_MIN_W, OB_MIN_H),
    Scene {
        id: "202",
        name: "preview-web-before-after",
        route: || crate::pages::surfaces::scene_route("preview"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "201l",
        name: "pr-check-log",
        route: || crate::pages::surfaces::scene_route("pr/log"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "201ra",
        name: "changes-revert-ask",
        route: || crate::pages::surfaces::scene_route("changes/ask"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "201h",
        name: "changes-history",
        route: || crate::pages::surfaces::scene_route("changes/history"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "202d",
        name: "preview-down",
        route: || crate::pages::surfaces::scene_route("preview/down"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "203",
        name: "file-markdown",
        route: || crate::pages::surfaces::scene_route("file/docs/launch-plan.md"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "204",
        name: "preview-mobile",
        route: || crate::pages::surfaces::scene_route("preview/mobile"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "205",
        name: "file-image",
        route: || crate::pages::surfaces::scene_route("file/assets/hero.png"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "206",
        name: "file-pdf",
        route: || crate::pages::surfaces::scene_route("file/docs/brand-guide.pdf"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "207",
        name: "file-csv",
        route: || crate::pages::surfaces::scene_route("file/research/checklist.csv"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "208",
        name: "file-json",
        route: || crate::pages::surfaces::scene_route("file/config/site.json"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "208t",
        name: "file-json-table",
        route: || crate::pages::surfaces::scene_route("file/data/launches.json"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "209",
        name: "file-code",
        route: || crate::pages::surfaces::scene_route("file/src/signup/useSignup.ts"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "209s",
        name: "file-code-split",
        route: || crate::pages::surfaces::scene_route("split/src/signup/useSignup.ts"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "210",
        name: "file-video-audio",
        route: || crate::pages::surfaces::scene_route("file/media/launch-film-v3.mp4"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "210m",
        name: "file-model-3d",
        route: || crate::pages::surfaces::scene_route("file/models/rocket.glb"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "211",
        name: "file-slides",
        route: || crate::pages::surfaces::scene_route("file/decks/site-launch.pptx"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "212",
        name: "surface-browser",
        route: || {
            // The chat beside the browser is the chat lane's own direct thread, at the moment Lead drives the page.
            crate::chat::stage(crate::chat::Moment::Browser212);
            crate::pages::surfaces::scene_route("dm/browser")
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "213",
        name: "surface-canvas",
        route: || crate::pages::surfaces::scene_route("canvas"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "218",
        name: "surface-page",
        route: || crate::pages::surfaces::scene_route("page"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "219",
        name: "surface-page-media",
        route: || crate::pages::surfaces::scene_route("page/media"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "220",
        name: "surface-page-pen",
        route: || crate::pages::surfaces::scene_route("page/pen"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "214",
        name: "surface-generated-tool",
        route: || crate::pages::surfaces::scene_route("tool"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "215",
        name: "surface-terminal",
        route: || crate::pages::surfaces::scene_route("terminal"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "216",
        name: "surface-desktop",
        route: || crate::pages::surfaces::scene_route("desktop"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "217",
        name: "surface-outputs",
        route: || crate::pages::surfaces::scene_route("outputs"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // W1 to W4 evidence: with SEQUENCE_SHOT_FAKES, a fake run's page in a folder outside Git.
    Scene {
        id: "w1c",
        name: "made-page-changes",
        route: || crate::pages::surfaces::made_page_shot::route("changes"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // W1 to W4 evidence: with SEQUENCE_SHOT_FAKES, a fake run's page in a folder outside Git.
    Scene {
        id: "w1f",
        name: "made-page-files",
        route: || crate::pages::surfaces::made_page_shot::route("outputs"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // W1 to W4 evidence: with SEQUENCE_SHOT_FAKES, a fake run's page in a folder outside Git.
    Scene {
        id: "w1p",
        name: "made-page-preview",
        route: || crate::pages::surfaces::made_page_shot::route("preview"),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "301",
        name: "automations-list",
        route: || Route::Automations,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "302",
        name: "automation-draft",
        route: || Route::Automation("draft".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "303",
        name: "new-schedule",
        route: || Route::Automation("new/schedule".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "304",
        name: "new-webhook",
        route: || Route::Automation("new/webhook".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "305",
        name: "new-git",
        route: || Route::Automation("new/git".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "306",
        name: "new-email",
        route: || Route::Automation("new/email".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "307",
        name: "new-manual",
        route: || Route::Automation("new/manual".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "308",
        name: "automation-detail",
        route: || Route::Automation("detail/site-check".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "309",
        name: "automation-run-log",
        route: || Route::Automation("run/site-check/1".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "310",
        name: "automation-templates",
        route: || Route::Automation("templates".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "311",
        name: "automation-icon-picker",
        route: || Route::Automation("new/schedule/icon".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "312",
        name: "automations-table",
        route: || Route::Automation("table".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "401",
        name: "home-overview",
        route: || crate::pages::home::scene(crate::pages::home::Preset::Overview),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: ALL_FOUR,
    },
    Scene {
        id: "401e",
        name: "home-empty",
        route: || crate::pages::home::scene(crate::pages::home::Preset::Empty),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "402",
        name: "home-usage",
        route: || crate::pages::home::scene(crate::pages::home::Preset::Usage),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "402w",
        name: "home-usage-week",
        route: || crate::pages::home::scene(crate::pages::home::Preset::UsageWeek),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "402q",
        name: "home-usage-quarter",
        route: || crate::pages::home::scene(crate::pages::home::Preset::UsageQuarter),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "402f",
        name: "home-usage-free",
        route: || crate::pages::home::scene(crate::pages::home::Preset::UsageFree),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // A sub-thread opened whole on the back end's data (shoot with SEQUENCE_SHOT_FAKES=none).
    Scene {
        id: "230s",
        name: "sub-thread-open",
        route: crate::chat::r4_scene::route,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // A Pilot that messaged two Pilots, on the back end's data (shoot with SEQUENCE_SHOT_FAKES).
    Scene {
        id: "330r",
        name: "pilots-messaged",
        route: crate::chat::gb_scene::route,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "330w",
        name: "pilots-talk-open",
        route: crate::chat::gb_scene::route,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "330d",
        name: "pilot-details",
        route: crate::chat::gb_scene::route,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "330l",
        name: "pilot-library",
        route: crate::chat::gb_scene::route,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "330e",
        name: "pilot-library-empty",
        route: crate::chat::gb_scene::route,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "330c",
        name: "channel-files",
        route: crate::chat::gb_scene::route,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "330p",
        name: "people-dm-files",
        route: crate::chat::gb_scene::people,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // A thread another of the person's computers runs, on the back end's own data (`chat::live_scene`): its reply
    // arriving, the run ended, and the link to that computer dropped while it worked.
    Scene {
        id: "616w",
        name: "thread-elsewhere-words",
        route: crate::chat::live_scene::route,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "616e",
        name: "thread-elsewhere-ended",
        route: crate::chat::live_scene::route,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "616o",
        name: "thread-elsewhere-off",
        route: crate::chat::live_scene::route,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Usage's Limits view (usage-truth slice 9, T3 Code's): a card per window.
    Scene {
        id: "402l",
        name: "home-usage-limits",
        route: || crate::pages::home::scene(crate::pages::home::Preset::UsageLimits),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Antigravity limits (T3 Code's probe): the keychain sign-in row and its one button.
    Scene {
        id: "402k",
        name: "home-usage-keychain",
        route: || crate::pages::home::scene(crate::pages::home::Preset::UsageKeychain),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "403",
        name: "home-docs",
        route: || crate::pages::home::scene(crate::pages::home::Preset::Docs),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "403s",
        name: "home-docs-search",
        route: || {
            nova_kit::controls::search_stage(crate::pages::home::docs::SEARCH, "launch");
            crate::pages::home::scene(crate::pages::home::Preset::Docs)
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "404",
        name: "home-waiting",
        route: || crate::pages::home::scene(crate::pages::home::Preset::Waiting),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "home-device-question",
        name: "home-device-question",
        route: || crate::pages::home::scene(crate::pages::home::Preset::DeviceQuestion),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // A friend's workspace invite on Home's Needs you: its ask, Decline and Join.
    Scene {
        id: "home-workspace-invite",
        name: "home-workspace-invite",
        route: || crate::pages::home::scene(crate::pages::home::Preset::WorkspaceInvite),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "405",
        name: "home-control",
        route: || crate::pages::home::scene(crate::pages::home::Preset::Control),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Mission Control's Needs you with nothing waiting (Home's card leads there; 401e is Home itself).
    Scene {
        id: "405e",
        name: "home-control-empty",
        route: || {
            let needs = crate::pages::factory::scene(crate::pages::factory::Preset::Needs);
            let _ = crate::pages::home::scene(crate::pages::home::Preset::Empty);
            needs
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "406",
        name: "home-control-advanced",
        route: || crate::pages::home::scene(crate::pages::home::Preset::ControlAdvanced),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "501",
        name: "factory-board",
        route: || crate::pages::factory::scene(crate::pages::factory::Preset::Board),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: ALL_FOUR,
    },
    Scene {
        id: "501l",
        name: "factory-list",
        route: || crate::pages::factory::scene(crate::pages::factory::Preset::List),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "501c",
        name: "factory-compact",
        route: || crate::pages::factory::scene(crate::pages::factory::Preset::Compact),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "501a",
        name: "factory-ask",
        route: || crate::pages::factory::scene(crate::pages::factory::Preset::Ask),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "502",
        name: "factory-later",
        route: || crate::pages::factory::scene(crate::pages::factory::Preset::Later),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "503",
        name: "factory-ticket",
        route: || crate::pages::factory::scene(crate::pages::factory::Preset::Ticket),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "504",
        name: "factory-ticket-followup",
        route: || crate::pages::factory::scene(crate::pages::factory::Preset::Followup),
        width: WINDOW_W,
        height: 1064.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "505",
        name: "factory-run-trace",
        route: || crate::pages::factory::scene(crate::pages::factory::Preset::RunTrace),
        width: WINDOW_W,
        height: 1064.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "506",
        name: "factory-checks-failing",
        route: || crate::pages::factory::scene(crate::pages::factory::Preset::ChecksFailing),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "507",
        name: "factory-approval",
        route: || crate::pages::factory::scene(crate::pages::factory::Preset::Approval),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "508",
        name: "factory-channel-to-tickets",
        route: crate::pages::factory::split::scene,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "601",
        name: "settings-general",
        route: || Route::Settings,
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Good Company BRAND.md 18: Appearance holds the look, the sidebar's density, steps of a run and motion.
    Scene {
        id: "601a",
        name: "settings-appearance",
        route: || Route::SettingsPage("appearance".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // B4: Appearance tall enough to show Code font at its end (T3 Code's code font row).
    Scene {
        id: "601f",
        name: "settings-appearance-code-font",
        route: || Route::SettingsPage("appearance".into()),
        width: WINDOW_W,
        height: 1400.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Appearance's Threads, where the run details stand, as each choice. Beside Appearance's own
    // scenes, whose route is the same; their Settings-only stage reaches no thread drawn after them.
    Scene {
        id: "ob-setting",
        name: "settings-run-details",
        route: || {
            use crate::chat::obs;
            obs::stage_settings(obs::Stage { scrolled: true, ..Default::default() });
            Route::SettingsPage("appearance".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "ob-setting-under",
        name: "settings-run-details-under",
        route: || {
            use crate::chat::obs;
            obs::stage_settings(obs::Stage { placement: obs::Placement::Under, scrolled: true, ..Default::default() });
            Route::SettingsPage("appearance".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // B4: Chats, after T3 Code's Threads settings: new chats' model and permissions, idle archive.
    Scene {
        id: "601t",
        name: "settings-chats",
        route: || Route::SettingsPage("threads".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // B4: Source control, after T3 Code's source control settings: git, gh, accounts per host.
    Scene {
        id: "601h",
        name: "settings-github",
        route: || Route::SettingsPage("github".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Source control with GitHub's details open: hosts, an added host, and the Nova GitHub App's way to Profile (S2, S3).
    Scene {
        id: "601j",
        name: "settings-github-details",
        route: || Route::SettingsPage("github/details".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // #613: under 960 px Settings opens on its nav list (SPEC UI-2).
    Scene {
        id: "601m",
        name: "settings-nav-list-min-window",
        route: || Route::Settings,
        width: 720.0,
        height: 480.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // #613, #801: the nav list scrolls; the shot runner stages it at its end.
    Scene {
        id: "601s",
        name: "settings-nav-list-scrolled",
        route: || Route::Settings,
        width: 720.0,
        height: 480.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // #613: General reflows: the page alone under its back row at the minimum window.
    Scene {
        id: "601g",
        name: "settings-general-min-window",
        route: || Route::SettingsPage("general".into()),
        width: 720.0,
        height: 480.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "602",
        name: "settings-account",
        route: || Route::SettingsPage("account".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: ALL_FOUR,
    },
    // #1495's account card: signed in, this computer approved and a new one waiting for Approve (602b);
    // signed out with the emailed code on its way (602c).
    Scene {
        id: "602b",
        name: "settings-account-signed-in",
        route: || {
            // Real ed25519 points: `KeyId` deserializes only valid keys.
            let key = nova_data::seq_shell::account::Identity::from_seed(&[9u8; 32])
                .key()
                .to_hex();
            let other = nova_data::seq_shell::account::Identity::from_seed(&[8u8; 32])
                .key()
                .to_hex();
            crate::pages::settings::stage_acct(
                nova_data::serde_json::json!({
                    "url": "https://id.example.com",
                    "signed_in": true,
                    "bound": true,
                    "person": {"id": "p-9f2c", "email": "sam@example.dev", "created_at": 0},
                    "machine": {"key": key, "person_id": "p-9f2c", "name": "MacBook Pro", "state": "active", "attested_at": 0, "added_at": 0},
                    "machines": [
                        {"key": key, "person_id": "p-9f2c", "name": "MacBook Pro", "state": "active", "attested_at": 0, "added_at": 0},
                        {"key": other, "person_id": "p-9f2c", "name": "Mac mini", "state": "pending", "attested_at": 0, "added_at": 0}
                    ]
                }),
                false,
            );
            Route::SettingsPage("account".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: ALL_FOUR,
    },
    Scene {
        id: "602c",
        name: "settings-account-code",
        route: || {
            crate::pages::settings::stage_acct(
                nova_data::serde_json::json!({"url": "https://id.example.com", "signed_in": false, "bound": false, "machines": []}),
                true,
            );
            Route::SettingsPage("account".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: ALL_FOUR,
    },
    Scene {
        id: "604",
        name: "settings-workspaces",
        route: || Route::SettingsPage("workspaces".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // #613: Workspaces does not reflow yet: it scrolls sideways under a back row (720) and beside the nav.
    Scene {
        id: "604m",
        name: "settings-workspaces-min-window",
        route: || Route::SettingsPage("workspaces".into()),
        width: 720.0,
        height: 480.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "604n",
        name: "settings-workspaces-1000",
        route: || Route::SettingsPage("workspaces".into()),
        width: 1000.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "604l",
        name: "settings-workspaces-1280",
        route: || Route::SettingsPage("workspaces".into()),
        width: 1280.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The whole page of one workspace, down to its Limits (the highest permission, the agents and the tools allowed).
    Scene {
        id: "604t",
        name: "settings-workspaces-limits",
        route: || Route::SettingsPage("workspaces".into()),
        width: WINDOW_W,
        height: 1500.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // 1050: Delete asks in the page, naming the workspace and what goes.
    Scene {
        id: "604x",
        name: "settings-workspaces-delete",
        route: || Route::SettingsPage("workspaces/harbor:delete".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The picker with the project worn plain (the glyph in its colour on no fill).
    Scene {
        id: "604u",
        name: "settings-workspaces-project-plain",
        route: || Route::SettingsPage("workspaces/harbor:plain".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "604k",
        name: "settings-workspaces-project-look",
        route: || Route::SettingsPage("workspaces/harbor:look".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // A project row's right-click menu (icon and colour, Copy path, the file manager, Remove).
    Scene {
        id: "604s",
        name: "settings-workspaces-project-menu",
        route: || Route::SettingsPage("workspaces/harbor:menu".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "604p",
        name: "settings-workspaces-add-menu",
        route: || Route::SettingsPage("workspaces/harbor:add".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "604q",
        name: "settings-workspaces-clone",
        route: || Route::SettingsPage("workspaces/harbor:clone".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "604r",
        name: "settings-workspaces-new-project",
        route: || Route::SettingsPage("workspaces/harbor:create".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "604b",
        name: "settings-workspaces-main",
        route: || Route::SettingsPage("workspaces/main".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "605",
        name: "settings-pilots",
        route: || Route::SettingsPage("pilots".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Export team and Import team (docs/TEAM-FILE.md): the page at the narrowest window, the review sheet on a team of
    // three (a rename, a default model, a left-out tool) and a refused file's sentence, at both widths.
    Scene {
        id: "605m",
        name: "settings-pilots-min-window",
        route: || Route::SettingsPage("pilots".into()),
        width: 720.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "605t",
        name: "settings-pilots-team-import",
        route: || {
            crate::pages::settings::team_file::stage_sheet();
            Route::SettingsPage("pilots".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "605tm",
        name: "settings-pilots-team-import-min-window",
        route: || {
            crate::pages::settings::team_file::stage_sheet();
            Route::SettingsPage("pilots".into())
        },
        width: 720.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "605r",
        name: "settings-pilots-team-refused",
        route: || {
            crate::pages::settings::team_file::stage_refused();
            Route::SettingsPage("pilots".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "605rm",
        name: "settings-pilots-team-refused-min-window",
        route: || {
            crate::pages::settings::team_file::stage_refused();
            Route::SettingsPage("pilots".into())
        },
        width: 720.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "605b",
        name: "settings-pilot-mark",
        route: || Route::SettingsPage("pilots/researcher/mark".into()),
        width: WINDOW_W,
        height: 1064.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // New Pilot, the one form (chat-style setup is dropped): the first run's "Make it yours" form and
    // Create Pilot. The talk's steps (605h to 605k) went with the talk.
    Scene {
        id: "605g",
        name: "settings-new-pilot",
        route: || {
            crate::pages::settings::describe::stage();
            Route::SettingsPage("pilots/new".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "606",
        name: "settings-pilot-detail",
        route: || Route::SettingsPage("pilots/researcher".into()),
        width: WINDOW_W,
        height: 1204.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "606r",
        name: "settings-pilot-detail-runs",
        route: || Route::SettingsPage("pilots/researcher/runs".into()),
        width: WINDOW_W,
        height: 1204.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607",
        name: "settings-providers",
        route: || Route::SettingsPage("providers".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607b",
        name: "settings-providers-accounts",
        route: || Route::SettingsPage("providers/claude".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607m",
        name: "settings-providers-models",
        route: || Route::SettingsPage("providers/claude/models".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607c",
        name: "settings-providers-connect-code",
        route: || Route::SettingsPage("providers/codex".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607y",
        name: "settings-providers-connect-claude-code",
        route: || Route::SettingsPage("providers/claude/code".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607d",
        name: "settings-providers-no-cli",
        route: || Route::SettingsPage("providers/gemini".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607e",
        name: "settings-providers-add-menu",
        route: || Route::SettingsPage("providers/add-menu".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607p",
        name: "settings-providers-add-picked",
        route: || Route::SettingsPage("providers/add-pick-claude".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607i",
        name: "settings-providers-add-identity",
        route: || Route::SettingsPage("providers/add-identity-claude".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607f",
        name: "settings-providers-add-card",
        route: || Route::SettingsPage("providers/add-openrouter".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607g",
        name: "settings-providers-add-browser-waiting",
        route: || Route::SettingsPage("providers/add-openrouter-waiting".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607h",
        name: "settings-providers-add-menu-min-window",
        route: || Route::SettingsPage("providers/add-menu".into()),
        width: 720.0,
        height: 480.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // 1034: Add provider's step 2 for Claude Code: its own login chosen (607v), the API key chosen with a fake key (607w).
    Scene {
        id: "607v",
        name: "settings-providers-add-signin",
        route: || Route::SettingsPage("providers/add-signin-claude".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607w",
        name: "settings-providers-add-signin-key",
        route: || Route::SettingsPage("providers/add-signin-claude-apikey".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // 1034: the same step 2 at the 720 px minimum window.
    Scene {
        id: "607x",
        name: "settings-providers-add-signin-key-min-window",
        route: || Route::SettingsPage("providers/add-signin-claude-apikey".into()),
        width: 720.0,
        height: 480.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // #613: Providers reflows beside the nav just above the 960 px breakpoint.
    Scene {
        id: "607n",
        name: "settings-providers-1000",
        route: || Route::SettingsPage("providers".into()),
        width: 1000.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "607l",
        name: "settings-providers-1280",
        route: || Route::SettingsPage("providers".into()),
        width: 1280.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "608m",
        name: "settings-agents-min-window",
        route: || Route::SettingsPage("agents".into()),
        width: 720.0,
        height: 480.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "608r",
        name: "settings-agents-720-review",
        route: || Route::SettingsPage("agents".into()),
        width: 720.0,
        height: 1500.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "608n",
        name: "settings-agents-1000",
        route: || Route::SettingsPage("agents".into()),
        width: 1000.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "608l",
        name: "settings-agents-1280",
        route: || Route::SettingsPage("agents".into()),
        width: 1280.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // #613: the back link with the keyboard on it (its focus ring), staged by the shot runner.
    Scene {
        id: "608f",
        name: "settings-agents-back-link-focused",
        route: || Route::SettingsPage("agents".into()),
        width: 720.0,
        height: 480.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "608",
        name: "settings-agents",
        route: || Route::SettingsPage("agents".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "608v",
        name: "settings-agents-versions",
        route: || Route::SettingsPage("agents/updating".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "608e",
        name: "settings-add-agent",
        route: || Route::SettingsPage("agents/new".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "609",
        name: "settings-modes",
        route: || Route::SettingsPage("agents/modes".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // #613: the table reflows under the reference's 760 card: at the minimum window, 1000 and 1280.
    Scene {
        id: "610m",
        name: "settings-models-min-window",
        route: || Route::SettingsPage("agents/models".into()),
        width: 720.0,
        height: 480.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "610n",
        name: "settings-models-1000",
        route: || Route::SettingsPage("agents/models".into()),
        width: 1000.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "610l",
        name: "settings-models-1280",
        route: || Route::SettingsPage("agents/models".into()),
        width: 1280.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "610fm",
        name: "settings-models-listed-720",
        route: || Route::SettingsPage("agents/listed".into()),
        width: 720.0,
        height: 480.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "610fn",
        name: "settings-models-listed-1000",
        route: || Route::SettingsPage("agents/listed".into()),
        width: 1000.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "610fl",
        name: "settings-models-listed-1280",
        route: || Route::SettingsPage("agents/listed".into()),
        width: 1280.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // #827: the real-data table with its columns at the wide window.
    Scene {
        id: "610fw",
        name: "settings-models-listed-1404",
        route: || Route::SettingsPage("agents/listed".into()),
        width: 1404.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "610",
        name: "settings-models",
        route: || Route::SettingsPage("agents/models".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // #613: the table reflows under the reference's 760 card: at the minimum window, 1000 and 1280.
    Scene {
        id: "611m",
        name: "settings-rules-min-window",
        route: || Route::SettingsPage("agents/rules".into()),
        width: 720.0,
        height: 480.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "611n",
        name: "settings-rules-1000",
        route: || Route::SettingsPage("agents/rules".into()),
        width: 1000.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "611l",
        name: "settings-rules-1280",
        route: || Route::SettingsPage("agents/rules".into()),
        width: 1280.0,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "611",
        name: "settings-rules",
        route: || Route::SettingsPage("agents/rules".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "612",
        name: "settings-skills",
        route: || Route::Page("skills".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "612t",
        name: "settings-team",
        route: || Route::Page("team".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Team after an Invite that could not leave this computer (no relay), and after one the relay took.
    Scene {
        id: "612u",
        name: "settings-team-invite-not-sent",
        route: || {
            crate::pages::settings::team::stage(crate::pages::settings::team::Said::NotSent("Bo Chen".into(), nova_data::sequence_core::members::NotSent::NoRelay));
            Route::Page("team".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The longest not-sent line (someone who is not a contact) at the smallest window: it wraps under the row.
    Scene {
        id: "612w",
        name: "settings-team-invite-not-a-contact-min",
        route: || {
            crate::pages::settings::team::stage(crate::pages::settings::team::Said::NotSent("Bo Chen".into(), nova_data::sequence_core::members::NotSent::NotAContact));
            Route::Page("team".into())
        },
        width: WINDOW_MIN_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "612v",
        name: "settings-team-invite-sent",
        route: || {
            crate::pages::settings::team::stage(crate::pages::settings::team::Said::Sent("Bo Chen".into()));
            Route::Page("team".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Team on a workspace this computer shares: a friend's invite in each state Invite a friend draws.
    Scene {
        id: "612x",
        name: "settings-team-friends",
        route: || {
            use crate::pages::settings::team::{stage_sharing, Friend, Sharing};
            let f = |key: &str, name: &str, state: Option<&str>| Friend { key: key.into(), name: name.into(), invite: state.map(|s| ("i".to_string(), s.to_string())) };
            stage_sharing(Sharing::Here { shared: true, friends: vec![f("b", "Bo Chen", Some("delivered")), f("c", "Fay Lin", Some("waiting")), f("d", "Dee Park", Some("declined")), f("e", "Eli Moss", None)] });
            Route::Page("team".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Before the first invite, at the smallest window with a long name: the notice and each sentence wrap under the row.
    Scene {
        id: "612y",
        name: "settings-team-friends-min",
        route: || {
            use crate::pages::settings::team::{stage_sharing, Friend, Sharing};
            let f = |name: &str, state: Option<&str>| Friend { key: "k".into(), name: name.into(), invite: state.map(|s| ("i".to_string(), s.to_string())) };
            stage_sharing(Sharing::Here { shared: false, friends: vec![f("Maximiliana Oyelaran Featherstonehaugh", Some("withdrawing")), f("Bo Chen", None)] });
            Route::Page("team".into())
        },
        width: WINDOW_MIN_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Team on a computer that joined a workspace a friend's computer hosts: where it is hosted, and Leave.
    Scene {
        id: "612z",
        name: "settings-team-joined",
        route: || {
            crate::pages::settings::team::stage_sharing(crate::pages::settings::team::Sharing::Joined { host: "Ana Ruiz".into(), leaving: false });
            Route::Page("team".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // One member on their own: their runs, tokens and what waits for approval, under "Team" (a press of their row).
    Scene {
        id: "612p",
        name: "settings-team-member",
        route: || {
            crate::pages::settings::team::stage_person("ana");
            Route::Page("team".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // On the computer that hosts a shared workspace: a friend's role menu, open (Admin, Member, Remove).
    Scene {
        id: "612r",
        name: "settings-team-role-menu",
        route: || {
            use crate::pages::settings::team::{stage_role_menu, stage_sharing, Sharing};
            stage_sharing(Sharing::Here { shared: true, friends: vec![] });
            stage_role_menu("cy");
            Route::Page("team".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Remove asks once, on the member's row: Cancel, then Remove.
    Scene {
        id: "612s",
        name: "settings-team-remove-asks",
        route: || {
            use crate::pages::settings::team::{stage_ask, stage_sharing, Ask, Sharing};
            stage_sharing(Sharing::Here { shared: true, friends: vec![] });
            stage_ask(Ask::Remove("sample".into(), "cy".into()));
            Route::Page("team".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Leave asks once, on a computer that joined: Cancel, then Leave.
    Scene {
        id: "612q",
        name: "settings-team-leave-asks",
        route: || {
            use crate::pages::settings::team::{stage_ask, stage_sharing, Ask, Sharing};
            stage_sharing(Sharing::Joined { host: "Ana Ruiz".into(), leaving: false });
            stage_ask(Ask::Leave("sample".into()));
            Route::Page("team".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The owner's Team after their team moved to another of their computers and its hand-over ended: Bo never caught
    // up, so one line tells them and offers a new code; Cy caught up and has none.
    Scene {
        id: "612o",
        name: "settings-team-behind",
        route: || {
            let (view, now) = crate::pages::settings::team::behind_sample();
            crate::pages::settings::team::stage_team(view, now);
            Route::Page("team".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Memory, Home's fourth view (its scene keeps its old name: the fidelity map knows it by it).
    Scene {
        id: "613",
        name: "settings-memory",
        route: nova_shell::sidebar::memory,
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The New note sheet open over the page (the sample draws it and saves nothing).
    Scene {
        id: "613a",
        name: "settings-memory-note",
        route: || {
            crate::pages::memory::stage_note();
            nova_shell::sidebar::memory()
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Requests: who asked memory what, and the notes Pilots added or changed.
    Scene {
        id: "613r",
        name: "settings-memory-requests",
        route: || {
            crate::pages::memory::stage_requests();
            nova_shell::sidebar::memory()
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // A fold's list: a run's note changes, each opening its own details.
    Scene {
        id: "613f",
        name: "settings-memory-requests-fold",
        route: || {
            crate::pages::memory::stage_fold();
            nova_shell::sidebar::memory()
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // A request's details: a change, with what it replaced and the note it wrote.
    Scene {
        id: "613q",
        name: "settings-memory-request-details",
        route: || {
            crate::pages::memory::stage_request();
            nova_shell::sidebar::memory()
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The last dream's notes open under its line, as See notes leaves them, with Undo.
    Scene {
        id: "613b",
        name: "settings-memory-dream",
        route: || {
            crate::pages::memory::stage_dream();
            nova_shell::sidebar::memory()
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "614",
        name: "settings-tools",
        route: || Route::SettingsPage("tools".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The Add MCP server sheet open over the page (the sample draws it and saves nothing).
    Scene {
        id: "614a",
        name: "settings-tools-add",
        route: || {
            crate::pages::settings::tools::stage_add();
            Route::SettingsPage("tools".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // The Built in chip: the browser's switch, which browser (their own Chrome or Nova's) and its link to Settings >
    // Browser, and the computer switch.
    Scene {
        id: "614i",
        name: "settings-tools-built-in",
        route: || {
            crate::pages::settings::tools::stage_built_in();
            Route::SettingsPage("tools".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Computer switched on while macOS still lacks Accessibility and Screen Recording: a link to each list.
    Scene {
        id: "614j",
        name: "settings-tools-computer-grants",
        route: || {
            crate::pages::settings::tools::stage_built_in();
            crate::pages::settings::tools::stage_computer_grants();
            Route::SettingsPage("tools".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Computer use: the top bar while an agent drives this computer (Take over), and once the person has it (Hand back).
    Scene {
        id: "cu1",
        name: "take-over-agent",
        route: || {
            crate::takeover::stage(Route::Dm("Lead".into()), crate::takeover::Who::Agent("TextEdit".into()));
            Route::Dm("Lead".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "cu1y",
        name: "take-over-you",
        route: || {
            crate::takeover::stage(Route::Dm("Lead".into()), crate::takeover::Who::You);
            Route::Dm("Lead".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Gmail and Calendar connected through Claude, Drive not connected yet.
    Scene {
        id: "614g",
        name: "settings-tools-google",
        route: || {
            crate::pages::settings::tools::stage_agents(vec![("gmail", "claude"), ("gmail", "codex"), ("calendar", "claude")], vec!["claude", "codex", "antigravity"]);
            Route::SettingsPage("tools".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Gmail through Claude and Codex, its Manage open: Add through another agent and Remove.
    Scene {
        id: "614k",
        name: "settings-tools-manage",
        route: || {
            crate::pages::settings::tools::stage_agents(vec![("gmail", "claude"), ("gmail", "codex"), ("calendar", "claude")], vec!["claude", "codex", "antigravity"]);
            crate::pages::settings::tools::stage_manage("gmail");
            Route::SettingsPage("tools".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Gmail's Add through another agent with three agents on this computer: the picker of those that do not bring it.
    Scene {
        id: "614p",
        name: "settings-tools-agent-picker",
        route: || {
            crate::pages::settings::tools::stage_agents(vec![("gmail", "claude"), ("calendar", "claude")], vec!["claude", "codex", "antigravity"]);
            crate::pages::settings::tools::stage_pick("gmail");
            Route::SettingsPage("tools".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Web search (Firecrawl) connected, by browser sign-in or by a pasted key (the row draws the two alike).
    Scene {
        id: "614wc",
        name: "settings-tools-web-search",
        route: || {
            crate::pages::settings::tools::stage_row(nova_data::sequence_core::connectors::WEB_SEARCH, nova_data::seq_shell::connectors::ToolState::Connected, None);
            Route::SettingsPage("tools".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Web search connected and waiting for its browser sign-in: Sign in, a key under Advanced, the cost still said.
    Scene {
        id: "614ws",
        name: "settings-tools-web-search-sign-in",
        route: || {
            crate::pages::settings::tools::stage_sign_in(nova_data::sequence_core::connectors::WEB_SEARCH, None);
            Route::SettingsPage("tools".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Web search after a search ran out of the month's free credits: the row says so in one sentence with the day.
    Scene {
        id: "614wx",
        name: "settings-tools-web-search-spent",
        route: || {
            use nova_data::sequence_core::connectors as cx;
            // Met mid December 2026: the row names January 1.
            let why = cx::limit_words(cx::Limit::Credits, std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_797_292_800));
            crate::pages::settings::tools::stage_row(cx::WEB_SEARCH, nova_data::seq_shell::connectors::ToolState::Broken, Some(why));
            Route::SettingsPage("tools".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // #720: an HTTP connector's own sign-in on its Tools row (Linear's; Slack comes through the person's agent, R2): waiting for it, the browser out at the sign-in host, and
    // the server's words when it refused.
    Scene {
        id: "614s",
        name: "settings-tools-sign-in",
        route: || {
            crate::pages::settings::tools::stage_sign_in("linear", None);
            Route::SettingsPage("tools".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "614t",
        name: "settings-tools-sign-in-browser",
        route: || {
            let url = "https://linear.app/oauth/authorize".into();
            let line = nova_data::seq_shell::providers::Connect::Browser {
                url,
                host: Some("linear.app".into()),
            };
            crate::pages::settings::tools::stage_sign_in("linear", Some(line));
            Route::SettingsPage("tools".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "614u",
        name: "settings-tools-sign-in-refused",
        route: || {
            let reason = crate::pages::settings::tools::REFUSED_SAMPLE.into();
            let line = nova_data::seq_shell::providers::Connect::Failed { reason };
            crate::pages::settings::tools::stage_sign_in("linear", Some(line));
            Route::SettingsPage("tools".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // #720 round 3: the saved sign-in was not renewed after the server's 401, in the code's own words.
    Scene {
        id: "614v",
        name: "settings-tools-sign-in-not-renewed",
        route: || {
            let why = nova_data::seq_shell::connectors::not_renewed(
                nova_data::seq_shell::connectors::REFRESH_REFUSED,
            );
            crate::pages::settings::tools::stage_not_renewed("linear", why);
            Route::SettingsPage("tools".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // B4: Browser, after T3 Code's Browser settings: which browser agents use, the person's own
    // Chrome by default.
    Scene {
        id: "614x",
        name: "settings-browser",
        route: || {
            crate::pages::settings::browser::stage_yours();
            Route::SettingsPage(crate::pages::settings::browser::PAGE.into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Their own Chrome picked with its remote debugging switch off, not yet attached: the hint and Open Chrome.
    Scene {
        id: "614y",
        name: "settings-browser-waiting",
        route: || {
            crate::pages::settings::browser::stage_waiting();
            Route::SettingsPage(crate::pages::settings::browser::PAGE.into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Nova's browser chosen, where the Sign-ins row stood: no sign-in is copied from the person's Chrome any more.
    Scene {
        id: "614w",
        name: "settings-browser-built-in",
        route: || {
            crate::pages::settings::browser::stage_nova();
            Route::SettingsPage(crate::pages::settings::browser::PAGE.into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "614b",
        name: "settings-tool-customise",
        route: || Route::SettingsPage("tools/github".into()),
        width: WINDOW_W,
        height: 1064.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // #1051 slice 4: 614b's grant row (account line, Disconnect, scope pills) at the minimum window.
    Scene {
        id: "614m",
        name: "settings-tool-customise-min-window",
        route: || Route::SettingsPage("tools/github".into()),
        width: 720.0,
        height: 1064.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "615",
        name: "settings-plugins",
        route: || Route::SettingsPage("plugins".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Add a plugin on Review: the shared step dialog over the Plugins page (Tools slice 2).
    Scene {
        id: "615a",
        name: "settings-plugins-add",
        route: || {
            crate::pages::settings::plugins::stage_dialog();
            Route::SettingsPage("plugins".into())
        },
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "616",
        name: "settings-sandboxes",
        route: || Route::SettingsPage("sandboxes".into()),
        width: WINDOW_W,
        height: 1064.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "617",
        name: "settings-devices",
        route: || Route::SettingsPage("devices".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "617o",
        name: "settings-devices-open",
        route: || Route::SettingsPage("devices/open".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "617m",
        name: "settings-devices-map",
        route: || Route::SettingsPage("devices/map".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "617mc",
        name: "settings-devices-map-chosen",
        route: || Route::SettingsPage("devices/map_chosen".into()),
        width: WINDOW_W,
        height: 1264.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // This computer's detail under the map, with "Host for new links and shares".
    Scene {
        id: "617mh",
        name: "settings-devices-map-host",
        route: || Route::SettingsPage("devices/map_here".into()),
        width: WINDOW_W,
        height: 1264.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "617ms",
        name: "settings-devices-map-search",
        route: || Route::SettingsPage("devices/map_search".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "617n",
        name: "settings-devices-add-computer",
        route: || Route::SettingsPage("devices/add_computer".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "617s",
        name: "settings-devices-add-server",
        route: || Route::SettingsPage("devices/add_server".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "617t",
        name: "settings-devices-this",
        route: || Route::SettingsPage("devices/this".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "617r",
        name: "settings-devices-read-held",
        route: || Route::SettingsPage("devices/read_held".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // Keep messages while you're away: the address field after the switch, and the mailbox on.
    Scene {
        id: "617k",
        name: "settings-devices-mailbox-setup",
        route: || Route::SettingsPage("devices/mailbox_setup".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "617ka",
        name: "settings-devices-mailbox-on",
        route: || Route::SettingsPage("devices/mailbox_on".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "628",
        name: "settings-checks",
        route: || Route::SettingsPage("checks".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "628a",
        name: "settings-checks-add",
        route: || Route::SettingsPage("checks/add".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "628o",
        name: "settings-checks-output",
        route: || Route::SettingsPage("checks/output".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "618",
        name: "settings-notifications",
        route: || Route::SettingsPage("notifications".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "619",
        name: "settings-voice",
        route: || Route::SettingsPage("voice".into()),
        width: WINDOW_W,
        height: 1014.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "620",
        name: "settings-shortcuts",
        route: || Route::SettingsPage("shortcuts/recording".into()),
        width: WINDOW_W,
        height: 1014.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "621",
        name: "settings-usage",
        route: || Route::SettingsPage("usage".into()),
        width: WINDOW_W,
        height: 1164.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "621s",
        name: "settings-usage-stress",
        route: || crate::pages::home::scene(crate::pages::home::Preset::UsageStress),
        width: WINDOW_W,
        height: 1164.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "622",
        name: "settings-routines",
        route: || Route::SettingsPage("routines".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "623",
        name: "settings-privacy",
        route: || Route::SettingsPage("privacy".into()),
        width: WINDOW_W,
        height: 1604.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    // autonomy-2: a denial card's "Allow in Settings" opens Privacy with the entry's row highlighted.
    Scene {
        id: "624",
        name: "settings-advanced",
        route: || Route::SettingsPage("advanced".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "626",
        name: "settings-import",
        route: || Route::SettingsPage("import".into()),
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
    Scene {
        id: "627",
        name: "settings-setup-pilot",
        route: || Route::SettingsPage("setup".into()),
        width: WINDOW_W,
        height: 964.0,
        flags: SceneFlags { link_card: false },
        variants: MAC_LIGHT_DARK,
    },
];

impl Scene {
    /// The canvas in GPUI pixels at the current zoom.
    pub fn canvas(&self) -> Size<Pixels> {
        size(u(self.width), u(self.height))
    }
}

pub fn find(id: &str) -> Option<&'static Scene> {
    SCENES
        .iter()
        .find(|s| s.id == id)
        .or_else(|| crate::pages::foundations::stages::find(id))
}

/// The reference file stem of a variant, as the PNGs are named ("102-channel-thread-win-dark").
pub fn variant_id(scene: &Scene, mode: Mode, chrome: Chrome) -> String {
    let mut s = scene.id.to_string();
    if chrome == Chrome::Win {
        s.push_str("-win");
    }
    if mode == Mode::Dark {
        s.push_str("-dark");
    }
    s
}

/// The @ list as the real box orders it (`chat::real` mentions): Pilots, then the linked computers, then the rest.
fn devices_at() -> Vec<nova_kit::controls::composer::Mention> {
    let (pilots, rest): (Vec<_>, Vec<_>) = crate::chat::refs::mention_picker_mixed_fixture().into_iter().partition(|m| m.hint.as_ref() == "Pilot" || m.hint.as_ref() == "Agent");
    pilots.into_iter().chain(crate::chat::real::device_mentions(&crate::chat::peer::devices_fixture())).chain(rest).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_variant_names_follow_the_pngs() {
        let mut ids: Vec<_> = SCENES.iter().map(|s| s.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), SCENES.len());
        let s = find("102").unwrap();
        assert_eq!(variant_id(s, Mode::Dark, Chrome::Win), "102-win-dark");
        assert_eq!(variant_id(s, Mode::Light, Chrome::Mac), "102");
        assert!(find("999").is_none());
    }

    /// Reading a scene's route leaves a held clock where it was, for every scene: tests read every route to list the
    /// Settings pages (menu_anchor), and a route that moved their held clock on left each page after it animating past
    /// the frames the test waits. The planted control: a route that moves the clock is caught.
    #[test]
    fn reading_a_scenes_route_never_moves_a_held_clock() {
        fn moves(route: &dyn Fn() -> nova_shell::Route) -> bool {
            let held = nova_kit::motion::now();
            nova_kit::motion::set_virtual_now(Some(held));
            let _ = route();
            let after = nova_kit::motion::now();
            nova_kit::motion::set_virtual_now(None);
            after != held
        }
        let planted = || {
            nova_kit::motion::set_virtual_now(Some(nova_kit::motion::now() + std::time::Duration::from_secs(2)));
            nova_shell::Route::Settings
        };
        assert!(moves(&planted), "control: a route that moves the clock is caught");
        let moved: Vec<&str> = SCENES.iter().filter(|s| moves(&s.route)).map(|s| s.id).collect();
        assert!(moved.is_empty(), "these scenes' routes move the clock: {moved:?}");
    }
}
