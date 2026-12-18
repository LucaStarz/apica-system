//! What the virtual machine asks of the system, one trait per domain: `Host` gathers them.

mod apps;
mod audio;
mod drawing;
mod files;
mod images;
mod input;
mod window;

pub use apps::AppsHost;
pub use audio::AudioHost;
pub use drawing::DrawHost;
pub use files::FileHost;
pub use images::ImageHost;
pub use input::InputHost;
pub use window::WindowHost;
