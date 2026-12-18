use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::results::Signal;

pub const DEFAULT_MENU_APP: &str = "APICA_MENU";

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum VmRights {
    Mod = 1,
    App = 2,
    Menu = 3,
}

impl VmRights {
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Mod => "MOD",
            Self::App => "APP",
            Self::Menu => "MENU",
        }
    }

    #[inline]
    pub const fn for_app_name(app_name: &str) -> Self {
        if const_str_eq(app_name, DEFAULT_MENU_APP) {
            Self::Menu
        } else {
            Self::App
        }
    }
}

const fn const_str_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut i = 0;
    while i < ab.len() {
        if ab[i] != bb[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[inline]
pub const fn required_rights(bytecode: BuiltinFunctionBytecode) -> VmRights {
    use BuiltinFunctionBytecode as B;
    match bytecode {
        B::SetSystemLanguage
        | B::SetSystemBirthday
        | B::SetSystemHourFormat
        | B::SetSystemFavoriteColor
        | B::LoadNewApicaDistribuable
        | B::UninstallApp
        | B::GetInstalledApps
        | B::GetAppVersion
        | B::LoadAppIcon => VmRights::Menu,

        B::LoadApplication | B::QuitApplication
        | B::SetWindowTitle
        | B::SetWindowResizable
        | B::SetWindowClearColor
        | B::SetWindowSize
        | B::SetFullscreen
        | B::SetCursorVisible
        | B::GetClipboardText
        | B::SetClipboardText
        | B::SetWindowPosition
        | B::CenterWindow
        | B::SetTargetFPS
        | B::SetVSync
        | B::SetWindowIcon
        | B::MinimizeWindow
        | B::MaximizeWindow
        | B::RestoreWindow
        | B::RequestWindowAttention
        | B::SetRendererSize
        | B::SetScalingMode
        | B::SetKeepScreenOn
        | B::SetMousePosition
        | B::SetMouseLocked
        | B::SetCursor
        | B::SetCursorImage
        | B::MessageBox
        | B::ShowNotification => VmRights::App,

        _ => VmRights::Mod,
    }
}

#[inline]
pub fn check_rights(
    current: VmRights,
    required: VmRights,
    func_name: &str,
) -> Result<(), Signal> {
    if current < required {
        Err(Signal::error(
            errors::PERMISSION_DENIED_ERROR,
            format!(
                "Insufficient rights for `APICA::{func_name}`: requires {}, current is {}",
                required.name(),
                current.name()
            ),
        ))
    } else {
        Ok(())
    }
}