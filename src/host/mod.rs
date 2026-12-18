pub mod actions;
pub mod apps;
pub mod datetime;
pub mod dialogs;
pub mod distribuable;
pub mod drawing;
pub mod effects;
pub mod extras;
pub mod files;
pub mod font;
pub mod geometry;
pub mod grid;
pub mod headless;
pub mod images;
pub mod input;
pub mod particles;
pub mod paths;
pub mod polygon;
pub mod clipboard;
pub mod random;
pub mod text;
pub mod settings;
pub mod store;
pub mod types;
pub mod ui;
pub mod window;

pub use headless::HeadlessHost;
use crate::vm::specs::AppSpecs;
use apica_common::constants::blend_mode::ApicaBlendMode;
pub use paths::is_valid_app_name;
pub use types::RenderCommand;
use particles::ParticleSettings;
use apica_common::constants::enums::ApicaMessageBoxKind;
pub use types::AudioCommand;
pub use types::{AudioStatus, Camera, CameraSetup, GamepadState, KeyState, LogLevel, Rgba, Shape, ShapeKind};

/// Font of the text drawn without a font of the application: no application font has this
/// identifier.
pub const BUILTIN_FONT_ID: u64 = 0;

pub trait Host {
    fn log(&mut self, level: LogLevel, message: &str, newline: bool);

    fn quit_application(&mut self);
    fn load_application(&mut self, app_name: &str) -> bool;
    /// Lets the user pick an Apica Distribuable (`.apd`) and installs it into the apps
    /// directory: `Ok(Some(name))` once installed, `Ok(None)` if the user cancelled,
    /// `Err` with the reason the file was refused.
    fn load_new_distribuable(&mut self) -> Result<Option<String>, String>;

    /// Deletes the installed application `app_name` and its files; `Err` holds the
    /// reason it cannot be (unknown, the menu, running).
    fn uninstall_application(&mut self, app_name: &str) -> Result<(), String>;
    /// Name of the current application.
    fn app_name(&self) -> &str;
    /// `version` spec of the current application.
    fn app_version(&self) -> &str;

    /// Whether the window receives the keyboard.
    fn is_window_focused(&self) -> bool;
    fn set_window_title(&mut self, title: &str);
    fn set_window_resizable(&mut self, resizable: bool);
    fn set_window_clear_color(&mut self, r: u8, g: u8, b: u8);
    fn set_window_size(&mut self, width: u32, height: u32);
    fn set_logical_size(&mut self, width: u32, height: u32);

    fn is_key_just_released(&self, key: u64) -> bool;
    fn is_key_released(&self, key: u64) -> bool;
    fn is_key_just_pressed(&self, key: u64) -> bool;
    fn is_key_pressed(&self, key: u64) -> bool;
    /// Gives the action `name` its keys and its gamepad buttons, in place of those it had.
    fn bind_action(&mut self, name: &str, keys: Vec<u64>, buttons: Vec<u64>);
    /// State of the action `name`, `None` when it is not bound.
    fn action_state(&self, name: &str) -> Option<KeyState>;

    /// Cursor position in logical (renderer) coordinates.
    fn get_mouse_position(&self) -> (f64, f64);
    /// Movement of the cursor since the last frame, in logical coordinates.
    fn get_mouse_delta(&self) -> (f64, f64);
    /// Wheel movement during the last frame, in lines (positive: away from the user).
    fn get_mouse_wheel(&self) -> f64;
    fn is_mouse_button_just_released(&self, button: u64) -> bool;
    fn is_mouse_button_released(&self, button: u64) -> bool;
    fn is_mouse_button_just_pressed(&self, button: u64) -> bool;
    fn is_mouse_button_pressed(&self, button: u64) -> bool;

    /// The next character typed during this frame (`APICA::GetCharPressed`), `None`
    /// when there is none left.
    fn next_typed_char(&mut self) -> Option<char>;
    /// Gamepad `pad` (0 for the first one), `None` when it is not connected.
    fn gamepad(&self, pad: u64) -> Option<&GamepadState>;
    /// Makes gamepad `pad` vibrate at `strength` (0 to 1) for `seconds`, replacing its
    /// vibration; nothing happens without such a gamepad.
    fn vibrate_gamepad(&mut self, pad: u64, strength: f64, seconds: f64);
    /// The key pressed last during this frame (a member of `APICA::Key`), `None` without
    /// one.
    fn last_key_pressed(&self) -> Option<u64>;
    /// What the key `key` types on the keyboard of the user, `None` when it is not known.
    fn key_label(&self, key: u64) -> Option<char>;
    fn set_fullscreen(&mut self, fullscreen: bool);
    fn is_fullscreen(&self) -> bool;
    fn set_cursor_visible(&mut self, visible: bool);
    /// Text of the clipboard, `None` when it holds none.
    fn get_clipboard_text(&mut self) -> Option<String>;
    fn set_clipboard_text(&mut self, text: &str) -> Result<(), String>;

    /// Generator of the `APICA::Random…` builtins.
    fn rng(&mut self) -> &mut random::Rng;

    fn load_spritesheet_2d(&mut self, path: &str, columns: u64, rows: u64) -> Option<u64>;
    fn unload_spritesheet_2d(&mut self, id: u64);
    fn draw_sprite_2d_at(&mut self, id: u64, frame: u64, x: f64, y: f64);
    /// Draws the frame stretched to `width` x `height` logical pixels.
    fn draw_sprite_2d_scaled_at(&mut self, id: u64, frame: u64, x: f64, y: f64, width: f64, height: f64);
    /// Draws the frame stretched to `width` x `height`, turned by `angle` radians
    /// around its centre, mirrored, its colour multiplied by `tint`.
    #[allow(clippy::too_many_arguments)]
    fn draw_sprite_2d_ex_at(
        &mut self,
        id: u64,
        frame: u64,
        position: (f64, f64),
        size: (f64, f64),
        angle: f64,
        flip: (bool, bool),
        tint: Rgba,
    );
    /// Draws `tiles` (a frame for each cell, row by row, an unknown one leaving the cell
    /// empty) in rows of `columns` cells from `position`.
    fn draw_tilemap(
        &mut self,
        id: u64,
        tiles: Vec<i32>,
        columns: u32,
        position: (f64, f64),
        tile_size: (f64, f64),
    );
    /// Draws the part `source` (x, y, width and height in pixels) of the image at
    /// `position`, stretched to `size`.
    fn draw_sprite_region(&mut self, id: u64, source: [f64; 4], position: (f64, f64), size: (f64, f64));
    /// Saves the screen at the end of the frame as the PNG file `path` of the
    /// application; `Err` holds the reason the path is refused.
    fn save_screenshot(&mut self, path: &str) -> Result<(), String>;
    fn get_spritesheet_2d_columns(&self, id: u64) -> u64;
    fn get_spritesheet_2d_rows(&self, id: u64) -> u64;
    fn get_spritesheet_2d_frames(&self, id: u64) -> u64;

    fn set_system_language(&mut self, lang: &str) -> bool;
    fn get_system_language(&self) -> &str;
    /// Sets the birthday from `"MM-DD"`; `false` if it is not a valid day of the year.
    fn set_system_birthday(&mut self, birthday: &str) -> bool;
    /// The birthday as `"MM-DD"`, `None` until it is set.
    fn get_system_birthday(&self) -> Option<String>;
    /// `false` unless `format` is a member of `APICA::HourFormat` (`ApicaHourFormat`).
    fn set_system_hour_format(&mut self, format: u64) -> bool;
    fn get_system_hour_format(&self) -> u64;
    /// `false` unless `color` is a `0xRRGGBB` value (no alpha).
    fn set_system_favorite_color(&mut self, color: u64) -> bool;
    fn get_system_favorite_color(&self) -> u64;

    /// Installed applications, sorted by name, the menu excluded: the name and the
    /// specs, `None` when the bytecode cannot be read.
    fn get_installed_apps(&self) -> Vec<(String, Option<AppSpecs>)>;
    /// Loads the `icon` image of the installed application `app_name` as a one-frame
    /// spritesheet; `None` if it declares none or the image cannot be read.
    fn load_app_icon(&mut self, app_name: &str) -> Option<u64>;
    /// `version` spec of the installed application `app_name`, `None` if it is not
    /// installed or cannot be read.
    fn get_app_version(&self, app_name: &str) -> Option<String>;

    fn get_delta_time(&self) -> f64;
    /// Seconds the current application has run, its pauses excluded.
    fn get_elapsed_time(&self) -> f64;
    /// Frames per second, measured over the last second.
    fn get_fps(&self) -> u64;
    /// Size of the window, in logical (unscaled) pixels.
    fn get_window_size(&self) -> (u32, u32);
    /// Size of the logical drawing area (the window size when the application declares
    /// none).
    fn get_renderer_size(&self) -> (u32, u32);
    /// Formats a millisecond timestamp (UTC), `%L` following the system hour format;
    /// `Err` holds the reason the format is invalid.
    fn get_formatted_datetime(&self, timestamp: u64, format: &str) -> Result<String, String>;
    fn get_actual_formatted_datetime(&self, format: &str) -> Result<String, String>;
    fn get_actual_milli_timestamp(&self) -> u64;

    /// Loads a TrueType or OpenType file, or an image of glyphs; `Err` holds the reason it
    /// cannot be loaded.
    fn load_font(&mut self, path: &str) -> Result<u64, String>;
    /// The font `id` if it has glyphs of their own widths, `None` for the others.
    fn get_vector_font(&self, id: u64) -> Option<&font::VectorFont>;
    fn unload_font(&mut self, id: u64);
    /// Draws `text` at `position`, the colour of its glyphs multiplied by `color`.
    fn display_text_at(&mut self, font: u64, text: &str, position: (f64, f64), size: f64, color: Rgba);
    fn draw_shape(&mut self, shape: Shape);
    /// Makes particles appear at `position`; they then move on their own.
    fn emit_particles(&mut self, position: (f64, f64), settings: &ParticleSettings);
    fn draw_particles(&mut self);
    fn clear_particles(&mut self);
    fn particle_count(&self) -> usize;
    /// Camera of the following draws (`Camera::IDENTITY` to draw on the screen).
    fn set_camera(&mut self, camera: Camera);
    fn get_camera(&self) -> Camera;
    /// Computes the camera again from what the application asks of it.
    fn set_up_camera(&mut self, setup: CameraSetup);
    fn get_camera_setup(&self) -> CameraSetup;
    /// How the following draws mix with what is below them.
    fn set_blend_mode(&mut self, mode: ApicaBlendMode);
    /// Keeps the following draws inside the rectangle (and the one of the clip already
    /// in place), until `end_clip` or the end of the canvas or frame.
    fn begin_clip(&mut self, x: f64, y: f64, width: f64, height: f64);
    /// Goes back to the clip in place before the last `begin_clip`.
    fn end_clip(&mut self);
    /// Shakes the screen by up to `intensity` logical pixels, fading out over
    /// `duration` seconds; a zero intensity or duration stops the shake.
    fn shake_camera(&mut self, intensity: f64, duration: f64);

    /// Reads a sound file from the application directory; `Err` holds the reason it
    /// cannot be loaded.
    fn load_sound(&mut self, path: &str) -> Result<u64, String>;
    fn unload_sound(&mut self, id: u64);
    /// Plays a sound once at `volume` (0 to 1); `false` if the application does not
    /// own `id`.
    fn play_sound(&mut self, id: u64, volume: f64) -> bool;
    /// Plays a sound as the music (replacing the current one); `false` if the
    /// application does not own `id`.
    fn play_music(&mut self, id: u64, looping: bool, volume: f64) -> bool;
    fn stop_music(&mut self);
    fn pause_music(&mut self);
    fn resume_music(&mut self);
    fn set_music_volume(&mut self, volume: f64);
    fn set_master_volume(&mut self, volume: f64);
    fn get_master_volume(&self) -> f64;
    /// Stops every play of a sound; `false` if the application does not own `id`.
    fn stop_sound(&mut self, id: u64) -> bool;
    /// Speed of the next plays of a sound (1 unchanged); `false` if the application
    /// does not own `id`.
    fn set_sound_pitch(&mut self, id: u64, pitch: f64) -> bool;
    /// Where the next plays of a sound are heard (-1 on the left, 1 on the right);
    /// `false` if the application does not own `id`.
    fn set_sound_pan(&mut self, id: u64, pan: f64) -> bool;
    /// Brings the volume of the music to `volume` over `seconds`.
    fn fade_music(&mut self, volume: f64, seconds: f64);
    /// Length of the music in seconds, `None` without a music or when it is not known.
    fn music_length(&self) -> Option<f64>;
    /// Moves the music to `seconds` from its start.
    fn seek_music(&mut self, seconds: f64);
    fn audio_status(&self) -> &AudioStatus;

    // Canvases: images the application draws on, then draws. `Err` holds the reason
    // of a failure.

    fn create_canvas(&mut self, width: u32, height: u32) -> Result<u64, String>;
    fn unload_canvas(&mut self, id: u64);
    /// Sends the next draws to the canvas `id`, until `end_canvas` or the next frame.
    fn begin_canvas(&mut self, id: u64) -> Result<(), String>;
    fn end_canvas(&mut self);
    fn clear_canvas(&mut self, id: u64, color: Rgba) -> Result<(), String>;
    /// Draws the canvas `id` at `position`, stretched to `size` (its own size when
    /// `None`), turned by `angle` radians, mirrored, its colour multiplied by `tint`.
    fn draw_canvas(
        &mut self,
        id: u64,
        position: (f64, f64),
        size: Option<(f64, f64)>,
        angle: f64,
        flip: (bool, bool),
        tint: Rgba,
    ) -> Result<(), String>;

    /// Reads the given WGSL stages from the application directory; `Err` holds the
    /// reason the shader cannot be loaded.
    fn load_shader(
        &mut self,
        vertex_path: Option<&str>,
        fragment_path: Option<&str>,
    ) -> Result<u64, String>;
    fn unload_shader(&mut self, id: u64);
    /// Selects the shader used by the next draws (`0` = built-in); `false` if the
    /// current application does not own `id`.
    fn use_shader(&mut self, id: u64) -> bool;
    /// Gives a shader its number `index`; `false` if the current application does not
    /// own `id`.
    fn set_shader_float(&mut self, id: u64, index: usize, value: f64) -> bool;
    /// Like `set_shader_float`, for a colour.
    fn set_shader_color(&mut self, id: u64, index: usize, color: Rgba) -> bool;

    // Files of the application, in its directory. `Err` holds the reason of a failure.

    /// Opens `path` in `mode` (a member of `APICA::FileMode`).
    fn open_file(&mut self, path: &str, mode: u64) -> Result<u64, String>;
    /// `false` if the application has no open file `id`.
    fn close_file(&mut self, id: u64) -> bool;
    /// The rest of the file `id`.
    fn read_file(&mut self, id: u64) -> Result<String, String>;
    /// The next line of the file `id`, `None` at its end.
    fn read_line(&mut self, id: u64) -> Result<Option<String>, String>;
    fn write_file(&mut self, id: u64, text: &str) -> Result<(), String>;
    fn file_exists(&self, path: &str) -> Result<bool, String>;
    fn directory_exists(&self, path: &str) -> Result<bool, String>;
    /// Size of a file, in bytes.
    fn file_size(&self, path: &str) -> Result<u64, String>;
    /// Moves a file (replacing the file `to`) or a directory (`to` must not exist).
    fn rename_file(&mut self, from: &str, to: &str) -> Result<(), String>;
    /// Copies a file, replacing the file `to`.
    fn copy_file(&mut self, from: &str, to: &str) -> Result<(), String>;
    /// Deletes a file or an empty directory.
    fn delete_file(&mut self, path: &str) -> Result<(), String>;
    /// Entries of a directory (`""` for the application directory), sorted;
    /// directories end with `/`.
    fn list_files(&self, directory: &str) -> Result<Vec<String>, String>;
    /// Creates a directory and its missing parents.
    fn create_directory(&mut self, path: &str) -> Result<(), String>;

    // Since 0.14.0.

    /// A new identifier of a resource of the current application.
    fn alloc_id(&mut self) -> u64;
    /// Adds a command to the frame.
    fn push_render_command(&mut self, command: RenderCommand);
    fn push_audio_command(&mut self, command: AudioCommand);
    fn window_state(&self) -> &window::WindowState;
    fn window_state_mut(&mut self) -> &mut window::WindowState;
    fn input_extras(&self) -> &input::InputExtras;
    fn app_extras(&self) -> &extras::AppExtras;
    fn app_extras_mut(&mut self) -> &mut extras::AppExtras;
    fn particles_mut(&mut self) -> &mut particles::Particles;
    fn key_state(&self, key: u64) -> Option<KeyState>;
    fn mouse_button_state(&self, button: u64) -> Option<KeyState>;
    /// The keys held down, in increasing order.
    fn pressed_keys(&self) -> Vec<u64>;
    /// Whether the application owns the sound `id`.
    fn owns_sound(&self, id: u64) -> bool;
    /// The image of the spritesheet `id`, `None` when it is unknown or cannot be read.
    fn picture(&mut self, id: u64) -> Option<std::sync::Arc<images::Picture>>;
    /// Reads an image file of the application.
    fn read_picture(&self, path: &str) -> Result<images::Picture, String>;
    /// A transparent image the application changes pixel by pixel, drawn like a spritesheet
    /// of one frame.
    fn create_image(&mut self, width: u32, height: u32) -> Result<u64, String>;
    /// Draws the image `id` with the pixels it has now; `Err` for an unknown image.
    fn update_image(&mut self, id: u64) -> Result<(), String>;
    /// The pixel `(x, y)` of the canvas as the last frame left it: `Ok(None)` until it has been
    /// read once, or outside the canvas.
    fn canvas_pixel(&mut self, id: u64, x: u64, y: u64) -> Result<Option<Rgba>, String>;
    /// Saves the canvas as the PNG file `path` of the application once the frame is drawn.
    fn save_canvas(&mut self, id: u64, path: &str) -> Result<(), String>;
    /// The widget, drawn on the screen, and what the user did with it.
    fn run_widget(&mut self, widget: ui::Widget) -> Result<ui::WidgetResult, String>;
    fn message_box(&mut self, kind: ApicaMessageBoxKind, title: &str, text: &str) -> bool;
    fn show_notification(&mut self, title: &str, text: &str);
    fn read_bytes(&self, path: &str) -> Result<Vec<u8>, String>;
    /// Writes a file, in place of what it held or after it (`append`).
    fn write_bytes(&mut self, path: &str, bytes: &[u8], append: bool) -> Result<(), String>;
    /// Deletes a directory, with what it holds when `recursive`.
    fn delete_directory(&mut self, path: &str, recursive: bool) -> Result<(), String>;
    /// When a file was last changed, in milliseconds since 1970 (UTC).
    fn modified_time(&self, path: &str) -> Result<u64, String>;
    /// Plays a sound once at `volume`, with this pitch and pan in place of its own when
    /// given; `false` if the application does not own `id`.
    fn play_sound_with(&mut self, id: u64, volume: f64, pitch: Option<f64>, pan: Option<f64>) -> bool;
    /// Plays a sound as the music, the current music fading out while it fades in over
    /// `seconds`; `false` if the application does not own `id`.
    fn crossfade_music(&mut self, id: u64, seconds: f64, looping: bool) -> bool;
    /// The values the application saved, and where they are saved.
    fn store(&mut self) -> Result<(&mut store::Store, std::path::PathBuf), String>;
}
