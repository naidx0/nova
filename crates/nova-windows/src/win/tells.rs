//! Whether Windows shows the messages that Nova sends. It asks nobody: the person switches them off in its settings.

use windows::UI::Notifications::{NotificationSetting, ToastNotificationManager};
use windows_core::HSTRING;

use crate::Messages;

pub fn messages(id: &str, then: impl Fn(Messages) + Send + 'static) {
    let is = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id)).and_then(|it| it.Setting());
    // Before the first message Windows does not know Nova, and says so in its own way. That is no no.
    let off = [
        NotificationSetting::DisabledForApplication,
        NotificationSetting::DisabledForUser,
        NotificationSetting::DisabledByGroupPolicy,
    ];
    then(if is.is_ok_and(|it| off.contains(&it)) { Messages::Off } else { Messages::Free });
}

pub fn asks_for_messages(id: &str, then: impl Fn(Messages) + Clone + Send + 'static) {
    messages(id, then);
}

pub fn page_of_messages(_: &str) -> String {
    "ms-settings:notifications".into()
}
