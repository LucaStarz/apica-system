use crate::utils::inputs::InputsMessage;

pub enum VMToSystemCommand {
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
}

pub enum SystemToVMCommand {
    /// Requests the VM to forcefully quit the current application
    ForceQuitCurrentApp,

    /// Requests the VM to load the next application
    LoadNextApp,

    /// Sends the new inputs information to the VM (inputs: InputsMessage)
    NewInputs(InputsMessage),
}