//! Interaction scenes: a page with one of this lane's overlays open (a right-click menu, a sheet), for
//! looking at them as the reference screens are looked at. They are not reference screens, so
//! `--scenes all` leaves them out; `--scene i-thread-menu --shot out.png` renders one.

use std::time::Duration;

use gpui::{point, px, App, Pixels, Point, Window};
use nova_kit::overlays::{self, Toast};
use nova_kit::units::{zoom, WINDOW_H, WINDOW_W};
use nova_kit::Mode;
use nova_shell::{Chrome, Route};

use super::first_run;
use crate::registry::Scene;
use crate::SceneFlags;

/// Around the button grid of the kit stage.
const STAGE_PAD: f32 = 28.;
const LIGHT_DARK: &[(Mode, Chrome)] = &[(Mode::Light, Chrome::Mac), (Mode::Dark, Chrome::Mac)];

macro_rules! stage {
    ($id:literal, $name:literal) => {
        Scene { id: $id, name: $name, route: || Route::Foundation($id), width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK }
    };
}

/// The draw stage's height: the Mark card down to its pad (Pilot states slice 6).
const DRAW_STAGE_H: f32 = 1180.0;

pub const STAGES: &[Scene] = &[
    stage!("i-thread-menu", "sidebar-thread-menu"),
    // T3 Code's settle on the sample: a thread row's hover check, the row's menu (Settle, Delete), the Threads head
    // with every thread settled, its archive box open over two settled threads, and Channels folded, lit for what it
    // hides.
    // Threads sit under Channels, above People (People at the bottom), so these scenes show them in a window with
    // every head open (they folded Channels while People sat above Threads).
    Scene { id: "i-settle-hover", name: "sidebar-settle-hover", route: || { super::sidebar_menu::stage_settle(&[], &[]); Route::Foundation("i-settle-hover") }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-settle-menu", name: "sidebar-settle-menu", route: || { super::sidebar_menu::stage_settle(&[], &[]); Route::Foundation("i-settle-menu") }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-threads-empty", name: "sidebar-threads-empty", route: || { super::sidebar_menu::stage_settle(&[("signup-form", 3), ("launch-email", 2), ("release-checklist", 1)], &[]); Route::Foundation("i-threads-empty") }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-settled-menu", name: "sidebar-settled-menu", route: || { super::sidebar_menu::stage_settle(&[("launch-email", 2), ("release-checklist", 1)], &[]); Route::Foundation("i-settled-menu") }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // The whole sidebar, Pilots, Channels, Threads and People open (People at the bottom), the Threads head hovered
    // so its + and chevron show (the arrow was not visible); Threads
    // folded, its chevron in sight; then the Threads head's archive box open over two settled threads, the head and
    // its cluster with it. Taller than a window, so People shows too.
    // The heads at rest, then Pilots, Channels and Threads hovered (three archived threads give
    // Threads its box), and the archive popover with 3 and with 12 rows.
    Scene { id: "i-heads-rest", name: "sidebar-heads-rest", route: || { super::sidebar_menu::stage_settle(&[], &[]); super::sidebar_menu::stage_archive(3); Route::Foundation("i-heads-rest") }, width: WINDOW_W, height: FINAL_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-heads-pilots", name: "sidebar-heads-pilots", route: || { super::sidebar_menu::stage_settle(&[], &[]); super::sidebar_menu::stage_archive(3); Route::Foundation("i-heads-pilots") }, width: WINDOW_W, height: FINAL_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-heads-channels", name: "sidebar-heads-channels", route: || { super::sidebar_menu::stage_settle(&[], &[]); super::sidebar_menu::stage_archive(3); Route::Foundation("i-heads-channels") }, width: WINDOW_W, height: FINAL_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // The pointer on New, so its key shows (at rest no row draws one).
    stage!("i-nav-hover", "sidebar-nav-hover"),
    Scene { id: "i-final-sidebar", name: "sidebar-final", route: || { super::sidebar_menu::stage_settle(&[], &[]); super::sidebar_menu::stage_archive(3); Route::Foundation("i-final-sidebar") }, width: WINDOW_W, height: FINAL_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-final-folded", name: "sidebar-final-folded", route: || { super::sidebar_menu::stage_settle(&[], &["Threads"]); Route::Foundation("i-final-folded") }, width: WINDOW_W, height: FINAL_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-final-archive", name: "sidebar-final-archive", route: || { super::sidebar_menu::stage_settle(&[], &[]); super::sidebar_menu::stage_archive(3); Route::Foundation("i-final-archive") }, width: WINDOW_W, height: FINAL_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-final-archive-12", name: "sidebar-final-archive-12", route: || { super::sidebar_menu::stage_settle(&[], &[]); super::sidebar_menu::stage_archive(12); Route::Foundation("i-final-archive-12") }, width: WINDOW_W, height: FINAL_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // The Home icon candidates from our set, each a Home row in the nav, the old house first.
    Scene { id: "i-home-icons", name: "sidebar-home-icon-candidates", route: || { crate::fixtures::stage_home_glyphs(HOME_CANDIDATES); Route::Foundation("i-home-icons") }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-fold-light", name: "sidebar-folded-head-light", route: || { super::sidebar_menu::stage_settle(&[], &[nova_shell::sidebar::CHANNELS]); Route::Foundation("i-fold-light") }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    stage!("i-channel-menu", "sidebar-channel-menu"),
    stage!("i-hidden-menu", "sidebar-hidden-menu"),
    stage!("i-dm-menu", "sidebar-pilot-menu"),
    stage!("i-goal", "goal-editor"),
    stage!("i-workspace-new", "new-workspace"),
    // #1215: two Pilots wearing object bodies (rocket, ghost) in the Pilots list, so their rows draw the bodies. A
    // stage, not a route with a side effect: the bodies go on the stage's own marks when it opens (`stage_bodies`).
    stage!("i-pilot-bodies", "settings-pilots-bodies"),
    // #1231: the gallery in one construction: Scout's mark page, whose Body row draws the bar face and all 15 bodies.
    stage!("i-pilot-gallery", "settings-pilot-body-gallery"),
    stage!("i-pilot-swatch-amber", "settings-pilot-swatch-amber"),
    stage!("i-pilot-swatch-violet", "settings-pilot-swatch-violet"),
    // Pilot states slice 6: Scout's mark page with Draw open on a sample drawing, its body previewed in four states.
    // Taller than a window: the pad sits under the gallery and the colour dots.
    Scene {
        id: "i-pilot-draw",
        name: "settings-pilot-draw",
        route: || Route::Foundation("i-pilot-draw"),
        width: WINDOW_W,
        height: DRAW_STAGE_H,
        flags: SceneFlags { link_card: false },
        variants: LIGHT_DARK,
    },
    // Pilot states slice 6b: Scout's mark page with Describe open on a few words and the teapot its Pilot drew, in
    // four states. As tall as the draw stage: the line sits under the gallery and the colour dots.
    Scene {
        id: "i-pilot-describe",
        name: "settings-pilot-describe",
        route: || Route::Foundation("i-pilot-describe"),
        width: WINDOW_W,
        height: DRAW_STAGE_H,
        flags: SceneFlags { link_card: false },
        variants: LIGHT_DARK,
    },
    // spaces1: two workspaces A{p1} and B{p2}, each with a thread, B current: the sidebar shows B's project only.
    Scene {
        id: "i-sidebar-switched",
        name: "sidebar-switched",
        route: || {
            super::workspace::stage_switched();
            Route::NewThread
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: LIGHT_DARK,
    },
    stage!("i-factory-menu", "factory-card-menu"),
    stage!("i-grips", "grips-sidebar-and-board"),
    stage!("i-grips-routines", "grips-routines"),
    // One board card under the pointer shows its grip; the rest of the page has none.
    stage!("i-grip-hover", "grip-hover-board"),
    stage!("i-auto-menu", "automation-row-menu"),
    stage!("i-remove-confirm", "remove-pilot-confirm"),
    stage!("i-usage-corner", "usage-corner-popover"),
    stage!("i-modal-pilot", "home-new-pilot-card"),
    stage!("i-modal-sandboxes", "home-sandboxes-card"),
    // A9: the Customize sheet on two of its tabs (Plugins, People), and the Settings sheet on Tools.
    stage!("i-modal-customize", "customize-sheet-plugins"),
    stage!("i-modal-customize-people", "customize-sheet-people"),
    stage!("i-modal-settings", "settings-sheet-tools"),
    // 607 is the old settings: the app opens Settings as this sheet; these shoot what it shows.
    stage!("i-modal-settings-providers", "settings-sheet-providers"),
    stage!("i-modal-settings-general", "settings-sheet-general"),
    // 236: onboarding's guided path on a fresh computer: Install, then the program's own sign-in.
    stage!("i-onboarding-install", "onboarding-install"),
    stage!("i-onboarding-signin", "onboarding-signin"),
    // 264: a provider Sequence cannot install keeps the step with the reason and the vendor's page.
    stage!("i-onboarding-blocked", "onboarding-blocked"),
    // 556: the one installed and signed-in program's tile comes in picked, Continue live.
    stage!("i-onboarding-ready", "onboarding-provider-ready"),
    // 769: the signed-out tile's key door open: the Providers key form under the step's dots.
    stage!("i-onboarding-key", "onboarding-key-form"),
    // 769 round 2: Save key refused (nothing pasted): the error toast, the form still open.
    stage!("i-onboarding-key-error", "onboarding-key-error"),
    // 846: the key form with a fake key typed, drawn as bullets, on onboarding and on Settings > Providers.
    stage!("i-onboarding-key-typed", "onboarding-key-typed"),
    // 1034: the Models fold-out with a custom model listed and the Add custom model form filled in.
    Scene { id: "i-providers-models-custom", name: "settings-providers-models-custom", route: || Route::SettingsPage("providers/claude/models-custom".into()), width: WINDOW_W, height: 1700.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-providers-empty", name: "settings-providers-empty", route: || Route::SettingsPage("providers/empty".into()), width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // Add agent while the program is checked, and after a program that is no ACP agent quit with a question.
    Scene { id: "i-agent-new-checking", name: "settings-agent-new-checking", route: || { crate::pages::settings::agent_page::pose_local(crate::pages::settings::agent_page::LocalPose { name: "Devin", program: "/usr/local/bin/devin", checking: true, said: (true, "Checking that Devin starts") }); Route::SettingsPage("agents/new".into()) }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-agent-new-failed", name: "settings-agent-new-failed", route: || { crate::pages::settings::agent_page::pose_local(crate::pages::settings::agent_page::LocalPose { name: "Devin", program: "/usr/local/bin/devin", checking: false, said: (false, "devin did not answer as an ACP agent. It printed: Trust /work/project?") }); Route::SettingsPage("agents/new".into()) }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-agent-new-registry", name: "settings-agent-new-registry", route: || { crate::pages::settings::registry_card::pose_registry(crate::pages::settings::registry_card::RegistryPose { list: Ok(vec![("claude-acp", "Claude Agent", "0.31.0", "ACP wrapper for Anthropic's Claude"), ("devin", "Devin", "2026.11.18", "Cognition's coding agent"), ("gemini", "Gemini CLI", "0.17.1", "Google's official CLI for Gemini"), ("goose", "goose", "1.14.0", "A local, extensible, open source AI agent"), ("opencode", "OpenCode", "1.0.85", "The open source coding agent")]), adding: Some("goose"), said: Some(("devin", true, "Added Devin. Its download was not checked: the list gives no checksum for it. Pick it in Runs on.")) }); Route::SettingsPage("agents/new".into()) }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-agent-new-registry-failed", name: "settings-agent-new-registry-failed", route: || { crate::pages::settings::registry_card::pose_registry(crate::pages::settings::registry_card::RegistryPose { list: Ok(vec![("devin", "Devin", "2026.11.18", "Cognition's coding agent"), ("opencode", "OpenCode", "1.0.85", "The open source coding agent")]), adding: None, said: Some(("opencode", false, "The download does not match the checksum the registry lists.")) }); Route::SettingsPage("agents/new".into()) }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-agent-new-registry-unread", name: "settings-agent-new-registry-unread", route: || { crate::pages::settings::registry_card::pose_registry(crate::pages::settings::registry_card::RegistryPose { list: Err("Could not get the list of coding apps: the registry did not answer in time."), adding: None, said: None }); Route::SettingsPage("agents/new".into()) }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-providers-key-typed", name: "settings-providers-key-typed", route: || Route::SettingsPage("providers/claude-key".into()), width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // app-update-1: Settings > General with the Updates card in its available state (a sample feed result).
    // T10: Settings > Devices with the Add device pairing row open on a fixed code.
    Scene { id: "i-device-pairing", name: "settings-device-pairing", route: || Route::SettingsPage("devices/pairing".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // Link a server: the same row with the line a server pastes, on a fixed code.
    Scene { id: "i-device-server", name: "settings-device-server", route: || Route::SettingsPage("devices/server".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-update-available", name: "settings-update-available", route: || Route::SettingsPage("general/update-available".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // The Updates card after a check found a release it could not verify: the one sentence and Check now.
    Scene { id: "i-update-refused", name: "settings-update-refused", route: || Route::SettingsPage("general/update-refused".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // The Updates card after a start dropped a staged update: its sentence on the card's line, and Check now.
    Scene { id: "i-update-start-refused", name: "settings-update-start-refused", route: || Route::SettingsPage("general/update-start-refused".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // B11: a project folder in the Files tab, the tree open and README.md previewed.
    Scene { id: "i-files-tree", name: "files-tree", route: || crate::pages::surfaces::scene_route("tree/README.md"), width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // 338: three toasts at three lifecycle moments on the frozen clock (see `toast_motion`).
    stage!("i-toast-motion", "toast-motion"),
    // 389: the shot runner's named pointer scene — the 102 thread with the pointer on the doc chip.
    Scene {
        id: "i-card-hover",
        name: "chat-card-hover",
        route: || {
            crate::chat::stage(crate::chat::Moment::Thread102);
            Route::Channel("site-launch".into())
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: LIGHT_DARK,
    },
    stage!("i-button-states", "button-states"),
    // #1029: every other kit control that takes the keyboard, drawn with its focus ring (a band on its own shape).
    stage!("i-focus-rings", "focus-rings"),
    // 805: People shows a code's preview before joining (a workspace's) and refuses a device code in one line; Devices
    // previews a device code with the pairing number, which stays on the page while the other computer's yes waits.
    // ui-w20: the sidebar's bottom-left pages menu open (People, Team, Memory, Skills, a hairline, Settings).
    // ui-w20: People as a page of its own, off that menu, with no Settings rail.
    Scene { id: "i-people-page", name: "page-people", route: || Route::Page("people".into()), width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // The same before the peer-chats notice is accepted, in the 720 px minimum window: the notice is a line under Add
    // friend, whose first press accepts it.
    Scene { id: "i-people-page-720", name: "page-people-720", route: || Route::Page("people".into()), width: nova_kit::units::WINDOW_MIN_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // The first run as steps on the sky, on the back end's data (SEQUENCE_SHOT_FAKES) with a computer staged: one
    // scene per step.
    stage!("i-first-run", "first-run"),
    // The sign-in step while a login waits for the code it printed: the row takes it.
    stage!("i-first-run-code", "first-run-code"),
    // The sign-in step with Other open: the rest of the coding apps, the ones found here first.
    stage!("i-first-run-other", "first-run-other"),
    stage!("i-first-run-you", "first-run-you"),
    stage!("i-first-run-pilot", "first-run-pilot"),
    stage!("i-first-run-look", "first-run-look"),
    stage!("i-first-run-model", "first-run-model"),
    stage!("i-first-run-folder", "first-run-folder"),
    // What the Pilot can use on this computer: nothing allowed yet; Accessibility allowed and Screen Recording opened
    // (Reopen); Chrome waiting for the person's Allow; all of it done.
    stage!("i-first-run-computer", "first-run-computer"),
    stage!("i-first-run-computer-one", "first-run-computer-one"),
    stage!("i-first-run-computer-allow", "first-run-computer-allow"),
    stage!("i-first-run-computer-done", "first-run-computer-done"),
    // GitHub on the computer step: its code shown with Copy code and open GitHub; signed in, this computer linked.
    stage!("i-first-run-github-code", "first-run-github-code"),
    stage!("i-first-run-github-done", "first-run-github-done"),
    stage!("i-first-run-ready", "first-run-ready"),
    // Continue from the first step to the second, held a quarter, half and three quarters of the way in (the motion).
    stage!("i-first-run-next-25", "first-run-next-25"),
    stage!("i-first-run-next-50", "first-run-next-50"),
    stage!("i-first-run-next-75", "first-run-next-75"),
    stage!("i-people-preview", "people-code-preview"),
    stage!("i-people-device-code", "people-device-code-refused"),
    stage!("i-devices-preview", "devices-code-preview"),
    // People slice 2: Settings > People with two friend joins and an invitation waiting (sample, no node).
    Scene { id: "i-people-asks", name: "settings-people-asks", route: || Route::Page("people/asks".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // 839: the same page in the 720 px minimum window: the asks' age and pills stack under their two lines.
    Scene { id: "i-people-asks-720", name: "settings-people-asks-720", route: || Route::Page("people/asks".into()), width: nova_kit::units::WINDOW_MIN_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // Workspace invites a friend sent: one waiting for an answer (the notice said before the yes), one joining, one
    // withdrawn; then the same in the 720 px minimum window, the pills under the words.
    Scene { id: "i-people-ws", name: "settings-people-ws", route: || Route::Page("people/ws".into()), width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-people-ws-720", name: "settings-people-ws-720", route: || Route::Page("people/ws".into()), width: nova_kit::units::WINDOW_MIN_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // 839: the invitation's sheet from a stranger, open over that page: the caution, the key, the quiet Accept.
    Scene { id: "i-people-add", name: "settings-people-add-friend", route: || Route::Foundation("i-people-add"), width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-people-inbox", name: "sidebar-people-inbox", route: || Route::Foundation("i-people-inbox"), width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-people-ask", name: "settings-people-ask-stranger", route: || Route::Foundation("i-people-ask"), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // Friends by GitHub name: Add friend with "@ana-kim" found (its sheet open) and a name with no card (its line).
    stage!("i-people-github", "settings-people-github"),
    stage!("i-people-github-missing", "settings-people-github-missing"),
    // A computer linked through the person's GitHub account says so on its row.
    Scene { id: "i-device-account", name: "settings-device-account", route: || Route::SettingsPage("devices/account".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // The person's GitHub account linked another computer: said once, wherever the app is, with Remove.
    stage!("i-device-joined", "devices-account-joined"),
    stage!("i-device-joined-circle", "devices-circle-joined"),
    // Profile signed in with GitHub: the account, Sign out, its name and picture offered, Friends can find me.
    Scene { id: "i-profile-github", name: "settings-profile-github", route: || Route::SettingsPage("account/github".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-device-joining", name: "settings-device-joining", route: || Route::SettingsPage("devices/joining".into()), width: WINDOW_W, height: 1700.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // 840: the other computer said yes; its row waits for this person's Link, which asks whether all six groups match.
    Scene { id: "i-device-held", name: "settings-device-held", route: || Route::SettingsPage("devices/confirm".into()), width: WINDOW_W, height: 1700.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    stage!("i-device-confirm", "devices-pairing-confirm"),
    // Remove on a linked computer asks first and says what removal does; at the default window and the narrowest.
    stage!("i-device-remove", "devices-remove-confirm"),
    Scene { id: "i-device-remove-narrow", name: "devices-remove-confirm-narrow", route: || Route::Foundation("i-device-remove-narrow"), width: 720.0, height: 720.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // The pop-ups with no scene of their own: a sandbox's Add sheet and its Run setup question over Devices, Send to
    // on a message and a computer step's shot full size over the thread, the update alert over General.
    stage!("i-sandbox-add", "devices-sandbox-add"),
    stage!("i-sandbox-setup", "devices-sandbox-setup"),
    stage!("i-send-to", "chat-send-to"),
    stage!("i-shot-full", "chat-shot-full"),
    stage!("i-update-alert", "settings-update-alert"),
    // 967: a computer waits for this one's yes; its Allow opens the same six-group sheet as the held row's Link.
    Scene { id: "i-device-wait", name: "settings-device-wait", route: || Route::SettingsPage("devices/wait".into()), width: WINDOW_W, height: 1700.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // 840 review: the maker keeps the pairing number on the other computer's row until its Link; why a link ended
    // (someone else answered the code, no yes here within 10 minutes) stays on the row the joining row used.
    Scene { id: "i-device-asked", name: "settings-device-asked", route: || Route::SettingsPage("devices/asked".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-device-ended", name: "settings-device-ended", route: || Route::SettingsPage("devices/ended".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-device-expired", name: "settings-device-expired", route: || Route::SettingsPage("devices/expired".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // 840 round 3: a yes held here when the app stopped ended as a no at the next start, said on that row.
    Scene { id: "i-device-restarted", name: "settings-device-restarted", route: || Route::SettingsPage("devices/restarted".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // A computer that removed this one: its row says the link has ended there, until Dismiss.
    Scene { id: "i-device-removed", name: "settings-device-removed", route: || Route::SettingsPage("devices/removed".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-device-removed-asked", name: "settings-device-removed-asked", route: || Route::SettingsPage("devices/removed-asked".into()), width: WINDOW_W, height: 1064.0, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // 529: Home's Waiting tab with the pointer on a row that has a reject, so its X shows left of Approve.
    Scene { id: "i-home-waiting-hover", name: "home-waiting-hover", route: || crate::pages::home::scene(crate::pages::home::Preset::Waiting), width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // 833: Needs you in the 720 px minimum window: each row's actions sit on a strip under its two lines.
    Scene { id: "i-home-needs-720", name: "home-needs-720", route: || crate::pages::home::scene(crate::pages::home::Preset::Waiting), width: nova_kit::units::WINDOW_MIN_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // 636: the detail sheet of a linked computer's question over Needs you: the whole question, Allow, Deny, Close.
    Scene {
        id: "i-home-device-question",
        name: "home-device-question-detail",
        route: || {
            crate::pages::home::scene(crate::pages::home::Preset::DeviceQuestion);
            Route::Foundation("i-home-device-question")
        },
        width: WINDOW_W,
        height: WINDOW_H,
        flags: SceneFlags { link_card: false },
        variants: LIGHT_DARK,
    },
    // 770: the first New thread offering Import everything, and the same thread once it ran.
    Scene { id: "i-import-offer", name: "new-thread-import-offer", route: || { crate::chat::stage(crate::chat::Moment::ImportOffer); Route::NewThread }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-import-done", name: "new-thread-import-done", route: || { crate::chat::stage(crate::chat::Moment::ImportDone); Route::NewThread }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-import-running", name: "new-thread-import-running", route: || { crate::chat::stage(crate::chat::Moment::ImportRunning); Route::NewThread }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-import-result", name: "new-thread-import-result", route: || { crate::chat::stage(crate::chat::Moment::ImportResult); Route::NewThread }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-import-failed", name: "new-thread-import-failed", route: || { crate::chat::stage(crate::chat::Moment::ImportFailed); Route::NewThread }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // 836: Settings > Import on sample rows (no folder of this computer is read): what it offers before anything came
    // in, the page right after Import everything, and one imported session open, read-only. (`i-import-done` is 770's.)
    Scene { id: "i-import-idle", name: "settings-import-idle", route: || Route::SettingsPage("import/idle".into()), width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-import-page-done", name: "settings-import-done", route: || Route::SettingsPage("import/done".into()), width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // The page mid-import: a loading bar or spinner shows while it says importing.
    Scene { id: "i-import-page-running", name: "settings-import-running", route: || Route::SettingsPage("import/running".into()), width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    Scene { id: "i-import-thread", name: "imported-thread", route: || { crate::chat::stage(crate::chat::Moment::Imported836); Route::Channel("site-launch".into()) }, width: WINDOW_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
    // The failed row at the narrowest window: the error wraps inside the card.
    Scene { id: "i-import-failed-720", name: "new-thread-import-failed-720", route: || { crate::chat::stage(crate::chat::Moment::ImportFailed); Route::NewThread }, width: nova_kit::units::WINDOW_MIN_W, height: WINDOW_H, flags: SceneFlags { link_card: false }, variants: LIGHT_DARK },
];

/// The pointer (scene CSS px) a named hover scene renders with; every other scene renders with
/// the pointer parked off-window. `i-card-hover`: the doc chip of the staged 102 thread (measured).
pub fn hover(id: &str) -> Option<(f32, f32)> {
    match id {
        "i-card-hover" => Some((735., 105.)),
        // The Signup form card on Mission Control's board, so its grip shows and no other does.
        "i-grip-hover" => Some((613., 234.)),
        // The "post" row, just left of where its X opens: shots park the pointer off-window for the
        // other tiles and a resting tween ends the fade in a frame, so point and X share a tile.
        "i-home-waiting-hover" => Some((1080., 152.)),
        // The sample's Signup form row, so its settle check shows. The archive scenes leave the pointer off the head:
        // the box shows because its popover is open.
        "i-settle-hover" => Some(SIGNUP_ROW),
        // The Threads head, so its + and chevron show; then the Pilots and Channels heads.
        "i-final-sidebar" => Some(THREADS_HEAD),
        "i-heads-pilots" => Some(PILOTS_HEAD),
        "i-heads-channels" => Some(CHANNELS_HEAD),
        // The New row, so its key shows.
        "i-nav-hover" => Some(NEW_ROW),
        // The tabs list's third row, so its x shows beside the open tab's check.
        "ob-tabs-menu" => Some(TABS_LIST_ROW),
        // Lead's tab at the least window, so its x shows over its words.
        "ob-tabs-hover" => Some(TABS_HOVER),
        _ => None,
    }
}

/// The final sidebar scenes' height: every section open, People above the foot.
pub(crate) const FINAL_H: f32 = 1240.0;
/// The house Home wore, then the candidates from our set for a start page that lights while anything waits.
const HOME_CANDIDATES: &[&str] = &["home", "inbox", "layout", "spark", "sun"];

/// Where the settle scenes point (scene CSS px, measured on their shots): the Signup form row, the first thread. Its
/// row stands at 702 to 762 in the 60 two-line rows.
const SIGNUP_ROW: (f32, f32) = (150., 712.);
/// The tabs list's third row in ob-tabs-menu (scene CSS px): the list hangs from the strip's chevron, its rows 32 tall.
const TABS_LIST_ROW: (f32, f32) = (1266., 182.);
/// Lead's tab, the second, in ob-tabs-hover (scene CSS px): the strip's chips at the least window.
const TABS_HOVER: (f32, f32) = (486., 75.);
/// The Threads head's right (scene CSS px): where the archive scenes' popover would hang with no box drawn, and where
/// the final sidebar points.
const THREADS_HEAD: (f32, f32) = (200., 631.);
/// The Pilots and Channels heads (scene CSS px, measured on the heads' rest shot).
const PILOTS_HEAD: (f32, f32) = (200., 207.);
const CHANNELS_HEAD: (f32, f32) = (200., 393.);
/// The nav's New row on macOS (scene CSS px): its 30 pitch from the nav's 91.
const NEW_ROW: (f32, f32) = (150., 106.);

/// A scene drawn with the keyboard on the header's back link, so its focus ring shows (#613).
pub fn focuses_back_link(id: &str) -> bool {
    id == "608f"
}

/// A scene drawn with the settings nav (list) scrolled to its end (#613, #801).
pub fn scrolls_nav_to_end(id: &str) -> bool {
    id == "601s"
}

/// How many times a scene is drawn before its picture is taken. Two as a rule (layout and keyed state, then settled);
/// a scene whose pop-up opens off a control's first drawing needs one more: the pop-up is measured on the frame after
/// that, and placed on the next.
pub fn passes(id: &str) -> usize {
    // 604p, 604q, 604r: the first pass draws Add project's row, the second opens what drops from it, the third draws that.
    // 102qm: the first pass paints the staged selection, the second draws the quote button and presses it, the third
    // draws its menu.
    // i-thread-menu, i-settle-menu, i-settled-menu: the menu opens after the first pass draws the sidebar it reads.
    // ob-under-open: the first pass paints the run line, the second opens its card as a popover from where the line
    // stands, the third draws it; ob-panels opens the header's + menu the same way. ob-browser: the first frame of the
    // fake browser lays the picture out, the next draws it there.
    // ob-tabs: the browser's picture as ob-browser; their list (ob-tabs-menu) opens from the chevron once the strip has
    // found it cut and drawn the chevron, and the pointer's row lights the pass after the list is drawn.
    if id == "ob-tabs-menu" {
        return 5;
    }
    // 101rc, 101r, 101rb: the computer list or the folder sheet opens off New's first drawing.
    if matches!(id, "617n" | "617s" | "201w" | "101rc" | "101r" | "101rb" | "p02a" | "604p" | "604q" | "604r" | "604s" | "102qm" | "102sn" | "102sp" | "102so" | "102st" | "i-thread-menu" | "i-settle-menu" | "i-settled-menu" | "i-final-archive" | "i-final-archive-12" | "ob-under-open" | "ob-panels" | "ob-browser") || id.starts_with("ob-tabs-") { 3 } else { 2 }
}

pub fn find(id: &str) -> Option<&'static Scene> {
    STAGES.iter().find(|s| s.id == id)
}

/// The first run's scenes, each at its step.
pub const FIRST_RUN: [(&str, first_run::Step); 18] = [
    ("i-first-run", first_run::Step::SignIn),
    ("i-first-run-code", first_run::Step::SignIn),
    ("i-first-run-other", first_run::Step::SignIn),
    ("i-first-run-you", first_run::Step::You),
    ("i-first-run-pilot", first_run::Step::Pilot),
    ("i-first-run-look", first_run::Step::Look),
    ("i-first-run-model", first_run::Step::Model),
    ("i-first-run-folder", first_run::Step::Folder),
    ("i-first-run-computer", first_run::Step::Computer),
    ("i-first-run-computer-one", first_run::Step::Computer),
    ("i-first-run-computer-allow", first_run::Step::Computer),
    ("i-first-run-computer-done", first_run::Step::Computer),
    ("i-first-run-github-code", first_run::Step::Computer),
    ("i-first-run-github-done", first_run::Step::Computer),
    ("i-first-run-ready", first_run::Step::Ready),
    ("i-first-run-next-25", first_run::Step::You),
    ("i-first-run-next-50", first_run::Step::You),
    ("i-first-run-next-75", first_run::Step::You),
];

/// Prepares the staged first run at the scene's step and returns its focused view: each step before it answered as a
/// person would (Claude Code signed in, the computer's name, every other step as it arrives).
pub(super) fn first_run_focused(id: &str, width: Option<f32>, window: &mut Window, cx: &mut App) -> Option<gpui::AnyElement> {
    let at = FIRST_RUN.iter().find(|s| s.0 == id)?.1;
    let api = nova_data::api(cx)?;
    cx.set_global(first_run::Staged(first_run::scene_providers()));
    let (_, t) = first_run::open(&api, first_run::scene_providers()).ok()?;
    {
        let s = api.store.lock().ok()?;
        let mut run = first_run::load(&s, first_run::scene_providers());
        while run.at.is_some_and(|s| s < at) {
            match run.at {
                Some(first_run::Step::SignIn) => run.signed(vec!["claude".into()]),
                Some(first_run::Step::You) => run.name = Some(nova_kit::platform::me().name),
                _ => {}
            }
            run.next();
        }
        first_run::save(&s, &run).ok()?;
    }
    let held = id.strip_prefix("i-first-run-next-").and_then(|p| p.parse::<f32>().ok()).map(|p| p / 100.);
    cx.set_global(first_run::Frame(held));
    if id == "i-first-run-code" {
        first_run::ask_for_code("codex", None, |_, _| Ok(()), cx);
    }
    if id == "i-first-run-other" {
        first_run::stage_other(cx);
    }
    stage_computer(id, cx);
    Some(first_run::focused_view_at(t, width, window, cx))
}

/// The computer step's scenes: what macOS still lacks, and the person's own Chrome, off, waiting for their Allow, or
/// attached.
fn stage_computer(id: &str, cx: &mut App) {
    use crate::pages::settings::browser::{self, Attaching, Now, Yours};
    use nova_data::seq_shell::computer::Grant;
    let (missing, chrome) = match id {
        "i-first-run-computer" => (vec![Grant::Accessibility, Grant::ScreenRecording], "off"),
        "i-first-run-computer-one" => (vec![Grant::ScreenRecording], "off"),
        "i-first-run-computer-allow" => (vec![], "allow"),
        "i-first-run-computer-done" => (vec![], "done"),
        "i-first-run-github-code" | "i-first-run-github-done" => (vec![], "done"),
        _ => return browser::stage_now(None),
    };
    // GitHub's row draws the sample sign-in: a scene never asks GitHub or the credential store.
    crate::pages::settings::github::sample_flow(true, cx);
    match id {
        "i-first-run-github-code" => crate::pages::settings::github::app_start(cx),
        "i-first-run-github-done" => crate::pages::settings::github::set_sample_signed_in(true, cx),
        _ => {}
    }
    crate::pages::settings::tools::stage_grants(Some(missing));
    if id == "i-first-run-computer-one" {
        first_run::stage_opened(cx);
    }
    let yours = Yours { name: "Chrome", switch_url: "chrome://inspect/#remote-debugging".into(), listening: chrome != "off" };
    let line = (chrome == "allow").then(|| browser::waiting(&yours));
    let choice = if chrome == "off" { browser::NOVA.0 } else { "yours" };
    browser::stage_now(Some(Now { choice, available: true, yours: Some(yours), attached: chrome == "done" }));
    cx.set_global(Attaching { busy: line.is_some(), line });
}

/// The page under a stage that does not open over the real channel (scene 102, `foundations::page`): Factory and
/// Automations for their menus, Home under its sheets, and the People, Devices and Pilots pages under theirs. The
/// sidebar lights its row, as it lights the page an overlay opens over.
pub fn backdrop(id: &str) -> Option<Route> {
    Some(match id {
        // 1048: the device question waits in Mission Control's Needs you.
        "i-factory-menu" | "i-grips" | "i-grip-hover" | "i-home-device-question" => Route::Factory,
        "i-grips-routines" | "i-auto-menu" => Route::Automations,
        "i-usage-corner" | "i-modal-pilot" | "i-modal-sandboxes" | "i-modal-customize" | "i-modal-customize-people" | "i-modal-settings" | "i-modal-settings-providers" | "i-modal-settings-general" => Route::Home,
        "i-people-preview" | "i-people-device-code" | "i-people-github" | "i-people-github-missing" => Route::Page("people".into()),
        "i-people-ask" => Route::Page("people/asks".into()),
        "i-people-inbox" => Route::Home,
        "i-people-add" => Route::Page("people/asks".into()),
        "i-devices-preview" => Route::SettingsPage("devices".into()),
        "i-pilot-bodies" => Route::SettingsPage("pilots".into()),
        "i-pilot-gallery" | "i-pilot-draw" | "i-pilot-describe" => Route::SettingsPage("pilots/scout/mark".into()),
        "i-pilot-swatch-amber" | "i-pilot-swatch-violet" => Route::SettingsPage("pilots/researcher/mark".into()),
        "i-device-confirm" => Route::SettingsPage("devices/confirm".into()),
        "i-device-remove" | "i-device-remove-narrow" => Route::SettingsPage("devices".into()),
        "i-sandbox-add" | "i-sandbox-setup" => Route::SettingsPage("devices".into()),
        "i-update-alert" => Route::SettingsPage("general".into()),
        _ => return None,
    })
}

/// A stage that draws a page of its own in place of the app's (the staged first run, the button states, the focus
/// rings): no row lights.
pub fn sheet(id: &str) -> bool {
    matches!(id, "i-button-states" | "i-focus-rings") || FIRST_RUN.iter().any(|s| s.0 == id)
}

/// The page under a stage: the staged first run, a kit sheet, else its [`backdrop`]'s page; `None` draws the real
/// channel, scene 102.
pub fn page(id: &str, window: &mut Window, cx: &mut App) -> Option<crate::pages::Page> {
    match id {
        id if FIRST_RUN.iter().any(|s| s.0 == id) => Some(crate::pages::Page { title: nova_shell::HeaderTitle::Plain(first_run::NOVA.into()), right: None, body: first_run_focused(id, None, window, cx)? }),
        "i-button-states" => Some(button_states_page(cx)),
        "i-focus-rings" => Some(focus_rings_page(window, cx)),
        _ => backdrop(id).map(|r| crate::pages::page(&r, SceneFlags::default(), window, cx)),
    }
}

fn button_states_page(cx: &mut App) -> crate::pages::Page {
    use gpui::{div, ClickEvent, IntoElement, ParentElement, SharedString, Styled};
    use nova_kit::controls::{Button, ButtonKind, Shot};
    use nova_kit::typeface::{label, Role};
    use nova_kit::{u, ActiveTheme};
    let t = cx.theme().clone();
    let click = |_: &ClickEvent, _: &mut Window, _: &mut App| {};
    let pending = |_: &ClickEvent, _: &mut Window, _: &mut App| async { Ok::<(), std::convert::Infallible>(()) };
    let kit = |row: &str| -> Vec<Button> {
        let id = |name: &str| SharedString::from(format!("{row}-{name}"));
        vec![
            Button::primary(id("primary"), "Save").on_click(click),
            Button::secondary(id("secondary"), "Cancel").on_click(click),
            Button::secondary(id("pill"), "Add agent").icon("plus").on_click(click),
            Button::new(id("quiet"), ButtonKind::Quiet).label("Skip").on_click(click),
            Button::quiet_text(id("link"), "Open").arrow().on_click(click),
            Button::icon_only(id("icon"), "search").on_click(click),
            Button::new(id("send"), ButtonKind::Send).on_click(click),
            Button::secondary(id("disabled"), "Disabled").disabled(),
        ]
    };
    let posed = |v: Vec<Button>, s: Shot| v.into_iter().map(|b| b.pose(s)).collect::<Vec<_>>();
    let async_kit = |row: &str, s: Shot| kit(row).into_iter().map(|b| b.on_async(pending).pose(s)).collect::<Vec<_>>();
    let row = |caption: &str, buttons: Vec<Button>| {
        div()
            .flex()
            .items_center()
            .gap(u(10.))
            .child(div().w(u(72.)).flex_none().child(label(caption, Role::NAME, t.text3)))
            .children(buttons)
    };
    let body = div()
        .size_full()
        .p(u(STAGE_PAD))
        .flex()
        .flex_col()
        .gap(u(14.))
        .child(row("rest", kit("rest")))
        .child(row("hover", posed(kit("hover"), Shot::Hovered)))
        .child(row("focus", posed(kit("focus"), Shot::Focused)))
        .child(row("press", posed(kit("press"), Shot::Pressed)))
        .child(row("loading", async_kit("loading", Shot::Loading)))
        .child(row("success", async_kit("success", Shot::Success)))
        .child(row("error", async_kit("error", Shot::Error)));
    crate::pages::Page { title: nova_shell::HeaderTitle::Plain("Buttons".into()), right: None, body: body.into_any_element() }
}

/// #1029: the kit controls besides the button, each wired and posed focused, so the ring shows on its own shape.
fn focus_rings_page(window: &mut Window, cx: &mut App) -> crate::pages::Page {
    use gpui::{div, IntoElement, ParentElement, Styled};
    use nova_kit::controls::{chip, focus, Composer, ComposerConfig, ListRow, Segmented, Slider, Toggle};
    use nova_kit::overlays::GlyphButton;
    use nova_kit::typeface::{label, Role};
    use nova_kit::{u, ActiveTheme};
    focus::pose_focused(&["ring-chip", "ring-toggle", "ring-seg", "ring-row", "ring-slider", "ring-glyph", "ring-glyph-pill", "ring-cmp-model"]);
    let t = cx.theme().clone();
    let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "claude-sonnet".into(), mentions: Default::default(), commands: Default::default() };
    let composer = window.use_keyed_state("ring-cmp", cx, |_, cx| Composer::new("ring-cmp", config, cx));
    let row = |caption: &str, e: gpui::AnyElement| {
        div().flex().items_center().gap(u(10.)).child(div().w(u(96.)).flex_none().child(label(caption, Role::NAME, t.text3))).child(e)
    };
    let body = div()
        .size_full()
        .p(u(STAGE_PAD))
        .flex()
        .flex_col()
        .gap(u(16.))
        .child(row("chip", chip("ring-chip", "Design").on_click(|_, _, _| {}).into_any_element()))
        .child(row("toggle", Toggle::new("ring-toggle", true).on_change(|_, _, _| {}).into_any_element()))
        .child(row("segmented", Segmented::view("ring-seg", ["Day", "Week", "Month"], 1).on_change(|_, _, _| {}).into_any_element()))
        .child(row("row", div().w(u(240.)).child(ListRow::new("ring-row", "Inbox").on_click(|_, _, _| {})).into_any_element()))
        .child(row("slider", Slider::new("ring-slider", 0.4, 10, 160.).on_change(|_, _, _| {}).into_any_element()))
        .child(row("glyph", GlyphButton::secondary("ring-glyph", "Retry").glyph("refresh").on_click(|_, _, _| {}).into_any_element()))
        .child(row("glyph pill", GlyphButton::primary("ring-glyph-pill", "Start").glyph("arrow-right").pill().on_click(|_, _, _| {}).into_any_element()))
        .child(row("composer", div().w(u(560.)).child(composer).into_any_element()));
    crate::pages::Page { title: nova_shell::HeaderTitle::Plain("Focus rings".into()), right: None, body: body.into_any_element() }
}

/// A pointer at CSS px `(x, y)` in window pixels.
fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x * zoom()), px(y * zoom()))
}

/// Opens what stage `id` shows. Called while the root view draws (it cannot read the root view then).
pub fn stage(id: &str, window: &mut Window, cx: &mut App) {
    let nova = window.root::<crate::Nova>().flatten().map(|n| n.downgrade());
    match id {
        // Signup form in the Threads list, unread so its menu offers Mark as read, and lit while the menu shows, as the
        // sidebar keeps the row whose menu is open. It opens once this frame is drawn: the menu reads the drawn sidebar.
        "i-thread-menu" => {
            if let Some(n) = nova {
                window.defer(cx, move |w, cx| {
                    let Some(section) = n.upgrade().and_then(|v| v.read(cx).model.sections.iter().position(|s| s.title.as_ref() == nova_shell::sidebar::THREADS)) else { return };
                    let at = at(SIGNUP_ROW.0, SIGNUP_ROW.1);
                    let entries = super::sidebar_menu::thread_entries_for_stage(n, "signup-form", "Signup form", true, nova_shell::sidebar::THREADS, at, cx);
                    nova_kit::overlays::context::open_at(super::sidebar_menu::THREAD_MENU, at, 220., entries, w, cx);
                    nova_shell::sidebar::menu_opened(nova_shell::sidebar::SidebarTarget::Thread { section, key: "signup-form".into() }, cx);
                });
            }
        }
        // The menus that read the drawn sidebar open once this frame is drawn (it cannot be read while it draws).
        "i-settle-menu" => {
            if let Some(n) = nova {
                window.defer(cx, move |w, cx| {
                    let at = at(SIGNUP_ROW.0, SIGNUP_ROW.1);
                    let entries = super::sidebar_menu::thread_entries_for_stage(n, "signup-form", "Signup form", false, nova_shell::sidebar::THREADS, at, cx);
                    nova_kit::overlays::context::open_at(super::sidebar_menu::THREAD_MENU, at, 220., entries, w, cx);
                });
            }
        }
        // The archive box's popover hangs from the box as drawn; the pointer stands in until it is.
        "i-settled-menu" | "i-final-archive" | "i-final-archive-12" => {
            if let Some(n) = nova {
                window.defer(cx, move |w, cx| super::sidebar_menu::open_settled(n, at(THREADS_HEAD.0, THREADS_HEAD.1), w, cx));
            }
        }
        // A channel's own menu (Slack's), on launch-film.
        "i-channel-menu" => {
            if let Some(n) = nova {
                let entries = super::sidebar_menu::channel_entries_for_stage(n, "launch-film", true, at(120., 331.));
                nova_kit::overlays::context::open_at(super::sidebar_menu::THREAD_MENU, at(120., 331.), 220., entries, window, cx);
            }
        }
        "i-hidden-menu" => {
            if let Some(n) = nova {
                let entries = super::sidebar_menu::section_entries_for_stage(n, &["Mobile app", "Research"]);
                nova_kit::overlays::context::open_at(super::sidebar_menu::SECTION_MENU, at(120., 283.), 220., entries, window, cx);
            }
        }
        "i-dm-menu" => {
            if let Some(n) = nova {
                let entries = super::sidebar_menu::dm_entries_for_stage(n, "Scout", false);
                nova_kit::overlays::context::open_at(super::sidebar_menu::DM_MENU, at(130., 600.), 220., entries, window, cx);
            }
        }
        "i-goal" => {
            super::goal::open(super::goal::Target::Sample, "Ship the signup page", None, window, cx);
        }
        "i-workspace-new" => {
            if let Some(n) = nova {
                super::workspace::open(n, window, cx);
            }
        }
        "i-factory-menu" => crate::pages::factory::board::open_card_menu(first_card(cx), at(360., 150.), window, cx),
        // Plan section 13, M3: every grip as its row hovered (the sidebar's rows and sections, the board's cards; the
        // routines' rows), where a pointer shows one at a time.
        "i-grips" | "i-grips-routines" => nova_kit::controls::show_all_grips(true),
        "i-auto-menu" => {
            let store = crate::pages::automations::store::store(cx);
            let id = store.read(cx).items.first().map(|a| a.id.clone()).unwrap_or_default();
            crate::pages::automations::open_row_menu_at(&store, &id, at(600., 196.), window, cx);
        }
        "i-modal-pilot" => crate::pages::settings::open_new_pilot(window, cx),
        "i-pilot-bodies" => crate::pages::settings::stage_bodies(window, cx),
        "i-pilot-gallery" => crate::pages::settings::stage_gallery(window, cx),
        "i-pilot-swatch-amber" => crate::pages::settings::stage_swatch(7, window, cx),
        "i-pilot-swatch-violet" => crate::pages::settings::stage_swatch(2, window, cx),
        "i-pilot-draw" => crate::pages::settings::stage_draw(window, cx),
        "i-pilot-describe" => crate::pages::settings::stage_describe(window, cx),
        "i-modal-sandboxes" => crate::pages::settings::open_sandboxes(window, cx),
        "i-modal-customize" => crate::pages::customize::open("plugins", window, cx),
        "i-modal-customize-people" => crate::pages::customize::open("people", window, cx),
        "i-modal-settings" => crate::pages::settings::open_sheet("tools", window, cx),
        "i-modal-settings-providers" => crate::pages::settings::open_sheet("providers", window, cx),
        "i-modal-settings-general" => crate::pages::settings::open_sheet("general", window, cx),
        "i-home-device-question" => crate::pages::home::waiting::detail(crate::pages::home::device_question_row(), window, cx),
        "i-usage-corner" => {
            super::usage_corner::open(nova_kit::overlays::place::Rect::new(10., WINDOW_H - 47., 204., 36.), window, cx);
        }
        "i-people-preview" | "i-devices-preview" => crate::pages::settings::sample_preview(id == "i-devices-preview", window, cx),
        "i-people-ask" => crate::pages::settings::sample_ask(window, cx),
        "i-people-inbox" => crate::pages::settings::sample_inbox(window, cx),
        "i-people-add" => crate::pages::settings::people::add_friend(window, cx),
        "i-people-device-code" => overlays::toast(Toast::error(nova_data::peers::A_DEVICE_CODE), cx),
        "i-people-github" => crate::pages::settings::sample_github("@ana-kim", window, cx),
        "i-people-github-missing" => crate::pages::settings::sample_github("@sam-ortiz", window, cx),
        "i-device-confirm" => crate::pages::settings::sample_confirm(window, cx),
        "i-device-remove" | "i-device-remove-narrow" => crate::pages::settings::sample_remove(window, cx),
        "i-device-joined" | "i-device-joined-circle" => crate::pages::settings::sample_joined(id == "i-device-joined", cx),
        "i-sandbox-add" => crate::pages::settings::sample_sandbox_add(window, cx),
        "i-sandbox-setup" => crate::pages::settings::sample_sandbox_setup(window, cx),
        "i-send-to" => drop(crate::chat::send_to::open_passage("Ship the signup form today. The launch email can wait for the review.".into(), None, window, cx)),
        "i-shot-full" => crate::chat::shots::sample_full(window, cx),
        "i-update-alert" => {
            overlays::toast(crate::pages::settings::general::alert(crate::pages::settings::general::sample_release()), cx);
        }
        "i-remove-confirm" => {
            nova_kit::overlays::context::confirm("sidebar-remove-pilot", "Delete Scout?", None, "Delete", true, |_, _| {}, window, cx);
        }
        _ => {}
    }
}

/// `i-toast-motion`, after `overlays::settle`: one toast settled in its dwell, one mid-exit
/// (faded, slid right, its slot closing on the one below) and one mid-enter (risen, fading in).
pub fn toast_motion(cx: &mut App) {
    overlays::toast_ago(Toast::done("Signup form merged").action("View", None, |_, _| {}), Duration::from_secs(2), cx);
    let warn = overlays::toast_ago(Toast::warn("Two links broke on the signup page"), Duration::from_secs(2), cx);
    overlays::dismiss_ago(warn, Duration::from_millis(50), cx);
    overlays::toast_ago(Toast::info("Scout joined #site-launch"), Duration::from_millis(30), cx);
}

fn first_card(cx: &mut App) -> i64 {
    let s = crate::pages::factory::state(cx);
    crate::pages::factory::data::columns(&s.tickets).first().and_then(|(_, v)| v.first()).map(|t| t.id).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::settings::state::{ui, ImportRun};

    /// A stage scene drawn in a window of its own, the way a shot draws it.
    fn staged<'a>(id: &str, cx: &'a mut gpui::TestAppContext) -> &'a mut gpui::VisualTestContext {
        cx.update(nova_kit::init);
        let route = (crate::registry::find(id).unwrap_or_else(|| panic!("{id} is registered")).route)();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(WINDOW_W), gpui::px(WINDOW_H)));
        vcx.run_until_parked();
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        vcx
    }

    /// A pop-up that had no scene has one, open on the one shell (its x drawn).
    fn opens_on_the_shell(id: &str, sheet: &str, close: &'static str, cx: &mut gpui::TestAppContext) {
        let vcx = staged(id, cx);
        assert_eq!(vcx.update(|_, cx| overlays::open_id(cx).map(|s| s.to_string())).as_deref(), Some(sheet), "{id} opens its pop-up");
        assert!(vcx.debug_bounds(close).is_some(), "{id}: the shell's x");
    }

    #[gpui::test]
    fn the_sandbox_add_scene_opens_on_the_shell(cx: &mut gpui::TestAppContext) {
        opens_on_the_shell("i-sandbox-add", "sandbox-sheet", "sandbox-close", cx);
    }

    #[gpui::test]
    fn the_sandbox_setup_scene_opens_on_the_shell(cx: &mut gpui::TestAppContext) {
        opens_on_the_shell("i-sandbox-setup", "sandbox-ask", "sandbox-ask-close", cx);
    }

    #[gpui::test]
    fn the_send_to_scene_opens_on_the_shell(cx: &mut gpui::TestAppContext) {
        opens_on_the_shell("i-send-to", crate::chat::send_to::PASSAGE, "send-passage-close", cx);
    }

    /// The step's words under the shot read as the shell's line under a title: second text at the shell's inset.
    #[gpui::test]
    fn the_shot_scene_opens_on_the_shell_with_its_line(cx: &mut gpui::TestAppContext) {
        let vcx = staged("i-shot-full", cx);
        assert_eq!(vcx.update(|_, cx| overlays::open_id(cx).map(|s| s.to_string())).as_deref(), Some(crate::chat::shots::FULL), "it opens");
        assert!(vcx.debug_bounds("shot-full-close").is_some(), "the shell's x");
        let (cap, sheet) = (vcx.debug_bounds("shot-full-caption").expect("the caption"), vcx.debug_bounds(crate::chat::shots::FULL).expect("the sheet"));
        assert_eq!(f32::from(cap.size.height), nova_kit::typeface::line_of(nova_kit::typeface::Role::SECONDARY), "the shell's line role");
        assert_eq!(f32::from(cap.left() - sheet.left()), nova_kit::controls::dialog::PAD, "the shell's inset");
    }

    /// Add people (102sp): its field label reads as every shell's labels, second text in its role.
    #[gpui::test]
    fn add_peoples_label_is_a_shell_label(cx: &mut gpui::TestAppContext) {
        let vcx = staged("102sp", cx);
        let word = vcx.debug_bounds("share-mode-label").expect("Their prompts");
        assert_eq!(f32::from(word.size.height), nova_kit::typeface::line_of(nova_kit::typeface::Role::SECONDARY), "a shell's field label");
    }

    #[gpui::test]
    fn the_update_alert_has_a_scene(cx: &mut gpui::TestAppContext) {
        let vcx = staged("i-update-alert", cx);
        let said = vcx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
        assert!(said.iter().any(|t| t.ends_with("is available")), "the update alert shows: {said:?}");
    }

    /// #1215: the bodies scene puts its bodies on marks of its own when it opens; calling its route (as the tests that walk
    /// every route do) leaves every Pilot's preset bare, and so does drawing the scene.
    #[gpui::test]
    fn the_bodies_scene_keeps_its_bodies_to_itself(cx: &mut gpui::TestAppContext) {
        use crate::pages::settings::marks::preset;
        use nova_kit::marks::body;
        let route = (crate::registry::find("i-pilot-bodies").expect("registered").route)();
        for slug in ["researcher", "scout"] {
            assert!(!body::chosen(&preset(slug)), "{slug} gets no pick when the route is called");
        }
        cx.update(nova_kit::theme::init);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        vcx.update(|_, cx| {
            for (slug, b) in [("researcher", "rocket"), ("scout", "ghost")] {
                assert_eq!(body::worn(&ui(cx).mark_of(slug)).map(|x| x.id.clone()).as_deref(), Some(b), "the scene's {slug}");
                assert!(!body::chosen(&preset(slug)), "{slug}'s preset gets no pick");
            }
        });
        // The sidebar's Direct rows paint `icons::drawn_spec` (through `spec::known`), and wear them too.
        vcx.run_until_parked();
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("direct-title").is_some(), "the sidebar's Direct section is drawn");
        for (m, b) in [(nova_kit::icons::Mark::Lead, "rocket"), (nova_kit::icons::Mark::Scout, "ghost")] {
            let drawn = nova_kit::icons::drawn_spec(m).expect("a house pilot has a look");
            assert_eq!(body::worn(&drawn).map(|x| x.id.clone()).as_deref(), Some(b), "the sidebar's {m:?} row");
        }
    }

    /// A shot with a back end (SEQUENCE_SHOT_FAKES) stages the computer step's GitHub row on the sample sign-in: its code
    /// scene shows the sample code and never starts a real sign-in, which would ask GitHub for a device code.
    #[gpui::test]
    fn the_github_scenes_never_start_a_real_sign_in(cx: &mut gpui::TestAppContext) {
        use crate::pages::settings::github;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(nova_data::testing::boot_temp("stage-github"), cx);
            assert!(!github::sampled(cx), "control: with a back end the sign-in is real until a scene says otherwise");
            stage_computer("i-first-run-computer", cx);
            assert!(github::sampled(cx), "a computer scene draws the sample sign-in");
            stage_computer("i-first-run-github-code", cx);
            let (starting, waiting, _) = github::app_flow(cx);
            assert!(!starting, "no real sign-in starts");
            assert_eq!(waiting.map(|p| p.user_code).as_deref(), Some("WDJB-MJHT"), "the sample code shows");
        });
    }

    /// 836: the three import scenes are registered and draw the real page and thread on sample rows: the page right after
    /// Import everything says what came in and marks each agent's row, the page before it only counts, a plain sample
    /// Import page after them is unstaged again, and the imported thread shows its read-only line and no composer.
    #[gpui::test]
    fn the_import_scenes_draw_the_page_and_a_read_only_thread(cx: &mut gpui::TestAppContext) {
        fn open<'a>(id: &str, cx: &'a mut gpui::TestAppContext) -> &'a mut gpui::VisualTestContext {
            let route = (crate::registry::find(id).unwrap_or_else(|| panic!("{id} is registered")).route)();
            let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
            vcx.run_until_parked();
            vcx
        }
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let rows = ["import-all", "history-claude-count", "history-codex-count", "import-source-claude-found", "import-source-codex-found", "import-source-cursor-missing"];
        let done = open("i-import-page-done", cx);
        // Contract change (minimal friction; the row says where things went): once
        // it worked, each kind that came in is a row, and the summary line that said the same is not drawn.
        for s in rows.into_iter().chain(["import-came-threads", "history-claude-imported", "history-codex-imported"]) {
            assert!(done.debug_bounds(s).is_some(), "done: {s} is drawn");
        }
        assert!(done.debug_bounds("import-line").is_none(), "done: no line repeats the rows");
        done.update(|_, cx| {
            let u = ui(cx);
            assert!(u.real.is_none(), "sample rows, not this computer's");
            let counted: usize = u.sessions.iter().flatten().map(|s| s.2).sum();
            assert_eq!((u.import_run, u.import_line.as_deref()), (ImportRun::Done, Some(format!("Imported 2 tools, 3 skills and {counted} sessions").as_str())), "the line counts the rows' sessions");
        });
        let idle = open("i-import-idle", cx);
        for s in rows {
            assert!(idle.debug_bounds(s).is_some(), "idle: {s} is drawn");
        }
        for s in ["import-line", "history-claude-imported", "history-codex-imported"] {
            assert!(idle.debug_bounds(s).is_none(), "idle: {s} is not drawn before an import");
        }
        let plain = open("626", cx);
        assert!(plain.debug_bounds("history-claude-count").is_none(), "the sample page keeps its own rows");
        plain.update(|_, cx| assert!(ui(cx).sources.is_none() && ui(cx).sessions.is_none(), "the staging is dropped"));
        let thread = open("i-import-thread", cx);
        assert!(thread.debug_bounds("imported-read-only").is_some(), "the thread says it is an imported session");
        assert!(thread.debug_bounds("composer-site-launch-box").is_none(), "no composer offers to send into it");
    }

    /// 836: an imported session open offers nothing that writes and says where it came from: no add-someone, no "#"
    /// before its title, no Turn into tickets, and its line names the agent; a thread made here keeps all three.
    #[gpui::test]
    fn an_imported_thread_names_its_source_and_offers_nothing_that_writes(cx: &mut gpui::TestAppContext) {
        use crate::chat::{more, view::imported_words};
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            cx.set_global(more::Tickets(std::rc::Rc::new(|_, _| {})));
        });
        let (_nova, here) = cx.add_window_view(|_, _| crate::Nova::new(Route::Channel("site-launch".into()), nova_shell::Chrome::Mac));
        here.run_until_parked();
        assert!(here.debug_bounds("hdr-add").is_some(), "a thread made here offers to add someone");
        // Contract change (Good Company BRAND.md 10): the room's name is the centred pill, read as drawn (the page's
        // title is built in a render, so it is not called from here).
        assert!(here.debug_bounds("channel-title").is_some(), "a channel's name is its pill");
        let offered = here.update(|_, cx| more::extra(&crate::chat::thread("site-launch", cx), cx).len());
        let route = (crate::registry::find("i-import-thread").expect("registered").route)();
        let (_nova, past) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        past.run_until_parked();
        assert!(past.debug_bounds("hdr-add").is_none(), "nobody is added to a read-only session");
        // Contract change (Good Company BRAND.md 16): search and the menu are rows in Details; the bar keeps its toggle.
        for s in ["hdr-pane", "imported-read-only"] {
            assert!(past.debug_bounds(s).is_some(), "{s} is drawn");
        }
        assert!(past.debug_bounds("channel-title").is_some(), "the session's title is its pill");
        past.update(|_, cx| {
            let view = crate::chat::thread("site-launch", cx);
            assert_eq!(more::extra(&view, cx).len() + 1, offered, "Turn into tickets is not offered; Fork is");
            let agent = view.read(cx).model.real.as_ref().map(|r| r.agent.to_string()).unwrap_or_default();
            assert_eq!(imported_words(&agent), "Imported from Claude Code. Read-only.");
        });
        assert_eq!(imported_words("codex"), "Imported from Codex. Read-only.");
        assert_eq!(imported_words(""), "Imported session. Read-only.", "an unknown source is not named");
    }

    /// 836: the Import page reads as done once everything came in: Import everything is the quiet button then and the
    /// filled one while something found is not imported. Contract change (the page must say which sections
    /// came in and where they went, memory included, with minimal friction): once
    /// rows say what came in and where it went, the result line under the sources is not drawn as well.
    #[gpui::test]
    fn the_import_page_reads_as_done_after_an_import(cx: &mut gpui::TestAppContext) {
        use crate::pages::settings::import_new;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        for (id, new) in [("i-import-page-done", false), ("i-import-idle", true)] {
            let route = (crate::registry::find(id).expect("registered").route)();
            let (_nova, page) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
            page.run_until_parked();
            assert!(page.debug_bounds("import-all").is_some(), "{id}: the button stays, to look again");
            assert!(page.debug_bounds("import-line").is_none(), "{id}: no result line beside the rows");
            let came = page.debug_bounds("import-came-threads").is_some();
            assert_eq!(came, !new, "{id}: once it ran, a row says what came in");
            page.update(|_, cx| {
                let sources = ui(cx).sources.clone().unwrap_or_default();
                assert_eq!(import_new(&sources, cx), new, "{id}: filled only while something found is not imported");
                assert!(!import_new(&[], cx), "{id}: nothing found, nothing new");
            });
        }
    }
}
