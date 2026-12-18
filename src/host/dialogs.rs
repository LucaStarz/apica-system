//! Messages of the applications to the user outside of their window: dialogs
//! (`APICA::MessageBox`) and notifications of the desktop (`APICA::ShowNotification`).

use apica_common::constants::enums::ApicaMessageBoxKind;

/// Shows a dialog and waits for the user: `true` when they agree (always for a message
/// that asks nothing). Without a window, nobody answers: `true`.
pub fn message_box(kind: ApicaMessageBoxKind, title: &str, text: &str) -> bool {
    #[cfg(feature = "gui")]
    {
        use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
        let level = match kind {
            ApicaMessageBoxKind::Warning => MessageLevel::Warning,
            ApicaMessageBoxKind::Error => MessageLevel::Error,
            ApicaMessageBoxKind::Info | ApicaMessageBoxKind::Confirmation => MessageLevel::Info,
        };
        let buttons =
            if kind == ApicaMessageBoxKind::Confirmation { MessageButtons::YesNo } else { MessageButtons::Ok };
        let answer =
            MessageDialog::new().set_level(level).set_title(title).set_description(text).set_buttons(buttons).show();
        !matches!(answer, MessageDialogResult::No | MessageDialogResult::Cancel)
    }
    #[cfg(not(feature = "gui"))]
    {
        let _ = (kind, title, text);
        true
    }
}

/// Shows a notification of the desktop, without waiting: `notify-send` on Linux. Elsewhere,
/// or when it cannot be shown, nothing happens.
pub fn notify(title: &str, text: &str) {
    #[cfg(target_os = "linux")]
    {
        let child = std::process::Command::new("notify-send")
            .arg("--app-name=Apica")
            .arg("--")
            .arg(title)
            .arg(text)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        // Waited for elsewhere, so that it does not stay a zombie.
        if let Ok(mut child) = child {
            std::thread::spawn(move || child.wait());
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (title, text);
    }
}

/// Keeps the screen from going to sleep while an application asks for it: `xdg-screensaver
/// reset` every [`KEEP_AWAKE_SECONDS`] on Linux, nothing elsewhere.
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub fn keep_screen_awake() {
    #[cfg(target_os = "linux")]
    {
        let child = std::process::Command::new("xdg-screensaver")
            .arg("reset")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            std::thread::spawn(move || child.wait());
        }
    }
}

/// Seconds between two calls of [`keep_screen_awake`].
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub const KEEP_AWAKE_SECONDS: f64 = 30.0;
