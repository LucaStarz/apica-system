mod apps;
mod arguments;
mod audio;
mod camera;
mod collisions;
mod files;
mod input;
mod methods;
mod particles;
mod random;
pub mod rights;
mod shapes;
mod sprites;
mod texts;
mod widgets;
mod window;

pub use crate::vm::builtins::rights::{DEFAULT_MENU_APP, VmRights, check_rights, required_rights};
use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::operations::builtins::functions;
use apica_common::results::{Element, OperationResult, Signal};
use apps::{app_functions, time_functions};
use arguments::{invalid, length, null};
use audio::{mixing_functions, sound_functions};
use camera::{camera_functions, effect_functions};
use collisions::{collision_functions, grid_functions};
use files::{data_functions, file_functions};
use input::{gesture_functions, input_functions};
use particles::{emitter_functions, particle_functions};
use random::random_functions;
use shapes::{curve_functions, shape_functions};
use sprites::{canvas_functions, image_functions, sprite_functions};
use texts::{text_functions, text_layout_functions};
use widgets::widget_functions;
use window::{screen_functions, window_functions};
use crate::host::Host;

pub use arguments::clamp_dimension;
pub use methods::{eval_builtin_method, eval_member_access, iterator_items};
pub use widgets::text_input;

pub fn eval_builtin_function(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    rights: VmRights,
    host: &mut dyn Host,
) -> OperationResult {
    let req = required_rights(bytecode);
    check_rights(rights, req, &format!("{bytecode:?}"))?;

    use BuiltinFunctionBytecode as B;
    // The functions of 0.14.0 and later.
    if bytecode as usize >= B::GetMonitorCount as usize {
        return match functions::call_function(bytecode, args) {
            Some(result) => result,
            None => eval_host_function(bytecode, args, host),
        };
    }
    match bytecode {

        // The computations, shared with the compiler.
        B::Abs
        | B::Sign
        | B::Min
        | B::Max
        | B::Clamp
        | B::Sqrt
        | B::Pow
        | B::Floor
        | B::Ceil
        | B::Round
        | B::Lerp
        | B::Sin
        | B::Cos
        | B::Tan
        | B::Atan2
        | B::ToRadians
        | B::ToDegrees
        | B::Distance
        | B::Angle
        | B::ParseInt
        | B::ParseUint
        | B::ParseFloat
        | B::RGBColor
        | B::RGBAColor
        | B::HSVColor
        | B::LerpColor
        | B::ColorWithAlpha
        | B::EaseIn
        | B::EaseOut
        | B::EaseInOut
        | B::Wrap
        | B::MoveTowards
        | B::Asin
        | B::Acos
        | B::Log
        | B::Exp
        | B::HexColor
        | B::GetColorRed
        | B::GetColorGreen
        | B::GetColorBlue
        | B::GetColorAlpha
        | B::LightenColor
        | B::DarkenColor
        | B::InvertColor
        | B::SmoothStep
        | B::Fract
        | B::Hypot
        | B::Remap
        | B::FormatFloat => functions::call_function(bytecode, args)
            .unwrap_or_else(|| Err(Signal::error(errors::ARGUMENT_ERROR, format!("`APICA::{bytecode:?}` is not a computation")))),
        B::RandomInt | B::RandomUint | B::RandomFloat | B::RandomFloatRange | B::RandomBool
        | B::Chance | B::SetRandomSeed | B::Noise2D => random_functions(bytecode, args, host),
        B::LoadFont | B::UnloadFont | B::DisplayTextAt | B::DisplayTextColoredAt
        | B::MeasureTextWidth | B::MeasureTextHeight | B::DisplayTextAlignedAt
        | B::DisplayTextWrappedAt | B::MeasureWrappedTextHeight => text_functions(bytecode, args, host),
        B::SetWindowTitle | B::SetWindowResizable | B::SetWindowClearColor
        | B::SetWindowSize | B::GetWindowWidth | B::GetWindowHeight | B::GetRendererWidth
        | B::GetRendererHeight | B::SetFullscreen | B::IsFullscreen | B::SetCursorVisible
        | B::GetClipboardText | B::SetClipboardText | B::IsWindowFocused => window_functions(bytecode, args, host),
        B::QuitApplication | B::LoadApplication | B::LoadNewApicaDistribuable
        | B::GetInstalledApps | B::LoadAppIcon | B::GetAppVersion | B::LogInfo
        | B::LogInfoNewLine | B::LogSuccess | B::LogSuccessNewLine | B::LogWarning
        | B::LogWarningNewLine | B::LogError | B::LogErrorNewLine | B::SetSystemLanguage
        | B::GetSystemLanguage | B::SetSystemBirthday | B::GetSystemBirthday
        | B::SetSystemHourFormat | B::GetSystemHourFormat | B::SetSystemFavoriteColor
        | B::GetSystemFavoriteColor | B::UninstallApp | B::GetAppName | B::GetOwnVersion => app_functions(bytecode, args, host),
        B::OpenFile | B::CloseFile | B::ReadFile | B::ReadLine | B::WriteFile | B::WriteLine
        | B::FileExists | B::DeleteFile | B::ListFiles | B::CreateDirectory | B::RenameFile
        | B::CopyFile | B::DirectoryExists | B::GetFileSize => file_functions(bytecode, args, host),
        B::LoadShader | B::UnloadShader | B::UseShader | B::CreateCanvas | B::UnloadCanvas
        | B::BeginCanvas | B::EndCanvas | B::ClearCanvas | B::DrawCanvasAt | B::DrawCanvasExAt
        | B::SetShaderFloat | B::SetShaderColor => canvas_functions(bytecode, args, host),
        B::LoadSpritesheet2D | B::UnloadSpritesheet2D | B::DrawSprite2DAt
        | B::DrawSprite2DScaledAt | B::GetSpritesheet2DColumns | B::GetSpritesheet2DRows
        | B::GetSpritesheet2DFrames | B::DrawSprite2DExAt | B::DrawTilemapAt
        | B::DrawSprite2DRegionAt => sprite_functions(bytecode, args, host),
        B::DrawRectangleAt | B::DrawRectangleOutlineAt | B::DrawCircleAt
        | B::DrawCircleOutlineAt | B::DrawEllipseAt | B::DrawEllipseOutlineAt | B::DrawLineAt
        | B::DrawTriangleAt | B::DrawTriangleOutlineAt | B::DrawRoundedRectangleAt
        | B::DrawRoundedRectangleOutlineAt | B::DrawPixelAt | B::DrawPolygonAt
        | B::DrawPolygonOutlineAt | B::DrawArcAt | B::DrawSectorAt
        | B::DrawGradientRectangleAt => shape_functions(bytecode, args, host),
        B::SetCamera | B::ResetCamera | B::SetCameraRotation | B::SetCameraBounds
        | B::WorldToScreenX | B::WorldToScreenY | B::GetMouseWorldX | B::GetMouseWorldY
        | B::ShakeCamera | B::BeginClip | B::EndClip | B::SetBlendMode | B::SaveScreenshot => camera_functions(bytecode, args, host),
        B::CheckRectsCollision | B::CheckCirclesCollision | B::CheckCircleRectCollision
        | B::IsPointInRect | B::IsPointInCircle | B::CheckLinesCollision
        | B::CheckLineRectCollision | B::IsPointInPolygon | B::MoveRect | B::MoveRectInTilemap
        | B::FindPath => collision_functions(bytecode, args, host),

        // Run by the virtual machine, which keeps the timers (see `VirtualMachine::call_timer_function`).
        B::After | B::Every | B::Tween | B::CancelTimer | B::IsTimerActive => Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("`APICA::{bytecode:?}` needs the virtual machine"),
        )),
        B::ParticleConfig | B::EmitParticles | B::DrawParticles | B::ClearParticles
        | B::GetParticleCount => particle_functions(bytecode, args, host),
        B::IsKeyJustReleased | B::IsKeyReleased | B::IsKeyJustPressed | B::IsKeyPressed
        | B::GetMouseX | B::GetMouseY | B::GetMouseWheel | B::IsMouseButtonJustReleased
        | B::IsMouseButtonReleased | B::IsMouseButtonJustPressed | B::IsMouseButtonPressed
        | B::GetCharPressed | B::IsGamepadConnected | B::IsGamepadButtonPressed
        | B::IsGamepadButtonJustPressed | B::IsGamepadButtonJustReleased
        | B::IsGamepadButtonReleased | B::GetGamepadAxis | B::GetMouseDeltaX
        | B::GetMouseDeltaY | B::VibrateGamepad | B::GetLastKeyPressed | B::GetKeyName
        | B::BindAction | B::IsActionPressed | B::IsActionJustPressed
        | B::IsActionJustReleased | B::IsActionReleased => input_functions(bytecode, args, host),
        B::GetDeltaTime | B::GetFormattedDateTime | B::GetActualFormattedDateTime
        | B::GetActualMilliTimestamp | B::GetFPS | B::GetElapsedTime | B::GetActualTimestamp
        | B::GetAnimationFrame => time_functions(bytecode, args, host),
        B::LoadSound | B::UnloadSound | B::PlaySound | B::PlayMusic | B::StopMusic
        | B::PauseMusic | B::ResumeMusic | B::SetMusicVolume | B::SetMasterVolume
        | B::GetMasterVolume | B::StopSound | B::SetSoundPitch | B::IsSoundPlaying
        | B::IsMusicPlaying | B::GetMusicPosition | B::SeekMusic | B::SetSoundPan
        | B::FadeMusic | B::GetMusicLength => sound_functions(bytecode, args, host),
        // Routed before this match.
        _ => eval_host_function(bytecode, args, host),
    }
}

/// Fastest time of an application, in times the real one.
const MAX_TIME_SCALE: f64 = 100.0;

/// Runs one of the functions added since 0.14.0 that need the host.
fn eval_host_function(bytecode: BuiltinFunctionBytecode, args: &[Element], host: &mut dyn Host) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    let name = &format!("{bytecode:?}");
    match bytecode {
        B::CreateEmitter | B::MoveEmitter | B::StopEmitter => emitter_functions(bytecode, args, host),
        B::IsKeyRepeated | B::GetTypedText | B::GetPressedKeys | B::GetKeyHoldTime
        | B::IsAnyKeyPressed | B::SetMousePosition | B::SetMouseLocked | B::SetCursor
        | B::SetCursorImage | B::IsMouseInWindow | B::IsDoubleClicked | B::IsMouseDragging
        | B::GetDragStartX | B::GetDragStartY | B::GetMouseWheelX | B::GetGamepadName
        | B::GetGamepadCount | B::SetGamepadDeadzone | B::GetLastGamepadButton
        | B::GetLastInputDevice => gesture_functions(bytecode, args, host),
        B::DrawPolylineAt | B::DrawSplineAt | B::DrawDashedLineAt | B::DrawBezierAt
        | B::DrawRingAt | B::DrawArrowAt | B::DrawGrid | B::DrawGradientCircleAt => curve_functions(bytecode, args, host),
        B::FlashScreen | B::FadeScreen | B::SetGlobalTint | B::SetAmbientLight
        | B::DrawLight => effect_functions(bytecode, args, host),
        B::DrawNineSliceAt | B::DrawTexturedPolygonAt | B::DrawSpriteBatch
        | B::DrawTiledBackground | B::GetPixelColor | B::GetCanvasPixelColor | B::SaveCanvas
        | B::CreateImage | B::SetImagePixel | B::UpdateImage | B::SetTextureFilter => image_functions(bytecode, args, host),

        // Time.
        B::SetTimeScale => {
            let scale = length(args, 0, "scale", name)?;
            if scale > MAX_TIME_SCALE {
                return Err(invalid("scale", format!("expected at most {MAX_TIME_SCALE}"), name));
            }
            host.app_extras_mut().time_scale = scale;
            null()
        }
        B::Button | B::Checkbox | B::Slider | B::ProgressBar | B::TextInput | B::Dropdown
        | B::TabBar | B::BeginScrollArea | B::EndScrollArea | B::Tooltip => widget_functions(bytecode, args, host),
        B::GetMusicVolume | B::GetSoundVolume | B::SetSoundVolume | B::SetSoundGroup
        | B::SetGroupVolume | B::GetGroupVolume | B::CrossfadeMusic | B::PlaySoundAt
        | B::PlaySoundRandomPitch | B::SetMusicLoop | B::PlayTone | B::SetAudioEffect
        | B::GetMusicSpectrum => mixing_functions(bytecode, args, host),
        B::DoSpritesCollide | B::CreateSpatialGrid | B::GridInsert | B::GridRemove
        | B::GridClear | B::QueryGrid | B::MoveCircle => grid_functions(bytecode, args, host),
        B::SaveData | B::LoadData | B::DeleteData | B::HasData | B::ListData
        | B::ReadAllText | B::ReadLines | B::WriteAllText | B::AppendText | B::ReadBytes
        | B::WriteBytes | B::DeleteDirectory | B::GetFileModifiedTime => data_functions(bytecode, args, host),
        B::GetMonitorCount | B::GetMonitorWidth | B::GetMonitorHeight
        | B::GetMonitorRefreshRate | B::SetWindowPosition | B::GetWindowX | B::GetWindowY
        | B::CenterWindow | B::SetTargetFPS | B::SetVSync | B::SetWindowIcon
        | B::MinimizeWindow | B::MaximizeWindow | B::RestoreWindow | B::IsWindowMinimized
        | B::IsWindowMaximized | B::RequestWindowAttention | B::SetRendererSize
        | B::SetScalingMode | B::SetKeepScreenOn | B::GetDPIScale | B::MessageBox
        | B::ShowNotification => screen_functions(bytecode, args, host),
        B::MeasureText | B::DisplayOutlinedTextAt | B::DisplayTextExAt | B::TruncateText
        | B::FormatNumber => text_layout_functions(bytecode, args, host),

        _ => Err(Signal::error(errors::ARGUMENT_ERROR, format!("`APICA::{name}` is not run by the host"))),
    }
}

#[cfg(test)]
pub(crate) mod tests;
