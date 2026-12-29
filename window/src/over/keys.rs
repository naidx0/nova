//! The one shortcut that works in every program: which keys, whether the system gives them, and the line in Settings.

use stencil_ui::input::Modifiers;
use stencil_ui::{Document, Event, Key, NodeId, ui};
use stencil_window::{AccelMods, Accelerator, Host};

use super::{both, keep, lets_go, makes, may, tells};
use crate::nova::Nova;
use crate::press::{hand, press, taken};

const MAC: bool = cfg!(target_os = "macos");
const NAME: &str = "Nova over every program";

/// The keys that are set are the ones the system gives us, or it says that somebody else has them.
pub fn takes(host: &mut Host) {
    let want = both(|b| b.set.keys.parse::<Accelerator>().ok().filter(|it| Some(*it) != b.has && !b.refused));
    let Some(keys) = want.filter(|_| may("keys")) else { return };
    if let Some(had) = both(|b| b.has.take()) {
        host.unregister_global_shortcut(had);
    }
    let took = host.register_global_shortcut(keys).is_ok();
    both(|b| (b.has, b.refused) = (took.then_some(keys), !took));
    // Settings say so.
    if let Some(large) = both(|b| b.large().cloned()) {
        large.send(|n| _ = n.my::<Asks>());
    }
}

/// The next keys that are pressed on that line are the new ones.
#[derive(Default)]
pub struct Asks(bool);

pub fn line(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let (on, keys, refused) =
        both(|b| (b.set.on, b.set.keys.parse::<Accelerator>().map(|it| it.to_string()), b.refused));
    let (asks, keys) = (nova.see::<Asks>().0, keys.unwrap_or_default());
    let about = match (on, asks, refused) {
        (false, ..) => "",
        (_, true, _) => "Press the new keys now. Esc leaves them as they are.",
        (.., true) => "Another program has these keys. Press here to choose others.",
        _ => "",
    };
    let caps = keys.split('+').map(|key| match key {
        "CmdOrCtrl" | "Meta" if MAC => "Cmd",
        "CmdOrCtrl" => "Ctrl",
        "Meta" => "Win",
        "Alt" if MAC => "Option",
        key => key,
    });
    ui!(retain doc, at =>
        <div class="settings-line settings-told"><span>{NAME}if !about.is_empty() { <span class="settings-about">{about}</span> }</span>
            if on {
                <button id="over-keys" class="act bare settings-caps" class:asks={asks} title="Choose other keys" on:click={press(|n| n.my::<Asks>().0 = true)}
                    on:keydown={move |doc: &mut Document, ev: &mut Event| {
                        if !asks { return; }
                        taken(ev);
                        let new = ev.key.and_then(|key| chord(key, ev.mods));
                        if ev.key == Some(Key::Escape) || new.is_some() { hand(doc, move |n| choose(n, new)); }
                    }}>for (i, key) in caps.enumerate(), key = i { <kbd class="settings-cap">{key}</kbd> }</button>
            }
            {|doc: &mut Document, at| crate::control::switch(doc, at, "over-on", NAME, on, turn_on)}
        </div>
    )
}

/// These, when a whole system can have them: a letter alone, or with Shift, belongs to whoever writes.
fn chord(key: Key, mods: Modifiers) -> Option<Accelerator> {
    let some = mods.primary || mods.secondary || mods.alt || matches!(key, Key::F(_));
    let mods = AccelMods {
        shortcut: mods.primary,
        ctrl: MAC && mods.secondary,
        meta: !MAC && mods.secondary,
        alt: mods.alt,
        shift: mods.shift,
    };
    (some && key.modifier().is_none() && key != Key::Escape).then(|| Accelerator::new(key, mods))
}

fn choose(nova: &mut Nova, new: Option<Accelerator>) {
    nova.my::<Asks>().0 = false;
    if let Some(new) = new {
        both(|b| (b.set.keys, b.refused) = (new.to_string(), false));
        keep();
        tells(|_, _| ());
    }
}

/// With it the small window comes and goes for good.
fn turn_on(nova: &mut Nova) {
    nova.my::<Asks>().0 = false;
    both(|b| b.set.on ^= true);
    keep();
    if both(|b| b.set.on) { nova.system(makes) } else { lets_go() }
}
