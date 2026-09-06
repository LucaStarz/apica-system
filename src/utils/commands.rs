use image::RgbaImage;
use crate::utils::inputs::InputsMessage;

pub enum VMToSystemCommand {
    /// Tells the system that the VM has failed to load the Main Menu application
    MainMenuLoadingFailed,

    /// Requests the system to update the window title (title: String)
    SetTitle(String),

    /// Requests the system to log information (info: String, coloration: &'static str)
    Log(String, &'static str),

    /// Requests the system to clear all data
    ClearAll,

    /// Requests the system to enable or disable logger for an application (app_name: String, enabled: bool)
    EnableLoggerFor(String, bool),

    /// Tells the system that a VM frame has finished
    FrameFinished,
    
    /// Requests the system to enable or disable the window's resizable functionality (enabled: bool)
    EnableResizable(bool),

    /// Requests the system to load a spritesheet (name: String, image: RgbaImage, sprite_width: u32, sprite_height: u32, is_linear: bool)
    LoadSpritesheet(String, RgbaImage, u32, u32, bool),

    /// Requests the system to unload a spritesheet (name: String)
    UnloadSpritesheet(String),

    /// Requests the system to draw a sprite at a position (spritesheet: String, frame: u32, x: f32, y: f32)
    DrawSpriteAt(String, u32, f32, f32),
    
    /// Requests the system to change the Clear Color of the renderer (color: wgpu::Color)
    SetClearColor(wgpu::Color),
    
    /// Requests the system to change the size of the window (width: u32, height: u32)
    SetWindowSize(u32, u32),

    /// Requests the system to load a font file (name: String, path: String)
    LoadFont(String, String),

    /// Requests the system to unload a font file (name: String)
    UnloadFont(String),

    /// Requests the system to display a text at a specific position (font: String, text: String, size: f32, x: f32, y: f32)
    DisplayTextAt(String, String, f32, f32, f32),
}

pub enum SystemToVMCommand {
    /// Requests the VM to quit the current application
    QuitCurrentApp,

    /// Requests the VM to load the next application
    LoadNextApp,

    /// Sends the new inputs information to the VM (inputs: InputsMessage)
    NewInputs(Box<InputsMessage>),
}

#[cfg(test)]
mod tests {
    use crate::utils::commands::{SystemToVMCommand, VMToSystemCommand};

    #[test]
    fn test_commands_size() {
        const COMMAND_SIZE_LIMIT: usize = 128;

        assert!(size_of::<VMToSystemCommand>() < COMMAND_SIZE_LIMIT, "VMToSystemCommand's size exceeds {} bytes (current: {} bytes)", COMMAND_SIZE_LIMIT, size_of::<VMToSystemCommand>());
        assert!(size_of::<SystemToVMCommand>() < COMMAND_SIZE_LIMIT, "SystemToVMCommand's size exceeds {} bytes (current: {} bytes)", COMMAND_SIZE_LIMIT, size_of::<SystemToVMCommand>());
    }
}