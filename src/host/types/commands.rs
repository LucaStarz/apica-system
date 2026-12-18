//! What the host asks of the renderer and of the audio player.

use std::path::PathBuf;
use std::sync::Arc;
use apica_common::constants::enums::{ApicaAudioEffect, ApicaSoundGroup, ApicaWave};
use apica_common::constants::graphics::blend_mode::ApicaBlendMode;
use apica_common::operations::builtins::functions::Rgba;
use crate::host::render::font::VectorFont;
use super::camera::{Camera, Clip};
use super::shapes::Shape;

#[derive(Debug, Clone, PartialEq)]
pub enum RenderCommand {
    ClearColor {
        r: u8,
        g: u8,
        b: u8,
    },
    LoadSpritesheet2D {
        id: u64,
        full_path: PathBuf,
        columns: u64,
        rows: u64,
    },
    UnloadSpritesheet2D {
        id: u64,
    },
    DrawSprite2D {
        spritesheet: u64,
        frame: u64,
        x: f32,
        y: f32,
        /// Drawn size; `None` keeps the frame's size.
        size: Option<(f32, f32)>,
        /// Radians, around the centre of the sprite.
        angle: f32,
        flip_x: bool,
        flip_y: bool,
        /// Multiplies the colour of the frame (`NO_TINT` keeps it).
        tint: Rgba,
    },
    /// Frames of a spritesheet laid out in a grid whose top-left corner is at `(x, y)`.
    DrawTilemap {
        spritesheet: u64,
        /// A frame for each cell, row by row; an unknown frame (`-1`) leaves it empty.
        tiles: Vec<i32>,
        /// Cells of a row, never zero.
        columns: u32,
        x: f32,
        y: f32,
        tile_width: f32,
        tile_height: f32,
    },
    /// The part `source` (x, y, width and height in pixels) of a spritesheet's image,
    /// stretched to `size`.
    DrawSpriteRegion {
        spritesheet: u64,
        source: [f32; 4],
        x: f32,
        y: f32,
        size: (f32, f32),
    },
    LoadFont {
        id: u64,
        full_path: PathBuf,
    },
    LoadVectorFont {
        id: u64,
        font: VectorFont,
    },
    UnloadFont {
        id: u64,
    },
    DisplayText {
        font: u64,
        text: String,
        x: f32,
        y: f32,
        size: f32,
        /// Multiplies the colour of the glyphs (`NO_TINT` keeps it).
        color: Rgba,
        /// Radians the text turns by around `(x, y)`.
        angle: f32,
    },
    /// A shader stage left to `None` uses the built-in one. The sources are the WGSL
    /// files as written by the application (without the shared prelude).
    LoadShader {
        id: u64,
        vertex_source: Option<String>,
        fragment_source: Option<String>,
    },
    UnloadShader {
        id: u64,
    },
    /// `0` selects the built-in shader.
    UseShader {
        shader: u64,
    },
    /// Gives the shader the number `index`, for the following draws.
    SetShaderFloat {
        shader: u64,
        index: usize,
        value: f32,
    },
    /// Gives the shader the colour `index`, for the following draws.
    SetShaderColor {
        shader: u64,
        index: usize,
        color: Rgba,
    },
    /// Shapes are always drawn with the built-in shape shader.
    DrawShape(Shape),
    /// The camera of the following draws, until the next `SetCamera`.
    SetCamera(Camera),
    /// How the following draws mix with what is below, until the next `SetBlendMode`.
    SetBlendMode(ApicaBlendMode),
    /// The rectangle the following draws are kept in, `None` for no limit. Every frame
    /// and every `SetTarget` starts without one.
    SetClip(Option<Clip>),
    /// Moves everything drawn from now on by `(x, y)` logical pixels on the screen
    /// (`APICA::ShakeCamera`), until the next `SetShake`.
    SetShake { x: f32, y: f32 },
    /// A transparent image of `width` x `height` pixels that the application draws on
    /// (`APICA::CreateCanvas`), drawn like a one-frame spritesheet of the same id.
    CreateCanvas { id: u64, width: u32, height: u32 },
    UnloadCanvas { id: u64 },
    /// Where the following draws go: a canvas, or the screen (`None`). Every frame
    /// starts on the screen.
    SetTarget(Option<u64>),
    /// Fills the canvas with `color` (`APICA::ClearCanvas`).
    ClearCanvas { id: u64, color: Rgba },
    /// Saves the screen as a PNG file once the frame is drawn.
    Screenshot { full_path: PathBuf },
    /// Multiplies the colour of every following draw, until the next `SetGlobalTint`.
    SetGlobalTint(Rgba),
    /// Gives the spritesheet `id` (of one frame) the RGBA `pixels`, row by row: a new
    /// image or new pixels of an image (`APICA::CreateImage`, `APICA::UpdateImage`).
    LoadImage { id: u64, width: u32, height: u32, pixels: Arc<[u8]> },
    /// Whether the spritesheet is drawn smoothed (`true`) or with sharp pixels when it is
    /// stretched.
    SetTextureFilter { id: u64, smooth: bool },
    /// Triangles filled with a frame of a spritesheet: the frame covers `bounds` (x, y,
    /// width, height), the rectangle around them.
    DrawTexturedTriangles { spritesheet: u64, frame: u64, triangles: Vec<[[f32; 2]; 3]>, bounds: [f32; 4], tint: Rgba },
    /// Saves the canvas as a PNG file once the frame is drawn.
    SaveCanvas { id: u64, full_path: PathBuf },
    /// Reads the pixels of the canvas once the frame is drawn (`APICA::GetCanvasPixelColor`).
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    ReadCanvas { id: u64 },
}

impl RenderCommand {
    /// Commands that change the renderer's state (GPU resources, clear colour,
    /// active shader), as opposed to drawing: they must survive an application switch.
    pub const fn is_state_command(&self) -> bool {
        !matches!(
            self,
            Self::DrawSprite2D { .. }
                | Self::DrawTilemap { .. }
                | Self::DrawSpriteRegion { .. }
                | Self::DisplayText { .. }
                | Self::DrawShape(_)
                | Self::SetTarget(_)
                | Self::SetClip(_)
                | Self::ClearCanvas { .. }
                | Self::Screenshot { .. }
                | Self::DrawTexturedTriangles { .. }
                | Self::SaveCanvas { .. }
                | Self::ReadCanvas { .. }
        )
    }
}

/// Audio of the current application, played by the windowed system. Volumes go from
/// 0 to 1.
#[derive(Debug, Clone, PartialEq)]
pub enum AudioCommand {
    /// The content of a sound file (WAV, Ogg Vorbis, MP3 or FLAC).
    LoadSound { id: u64, data: Arc<[u8]> },
    UnloadSound { id: u64 },
    /// Plays the sound once, over the other sounds, with its own pitch and pan unless
    /// they are given.
    PlaySound { id: u64, volume: f32, pitch: Option<f32>, pan: Option<f32> },
    /// Stops every play of the sound.
    StopSound { id: u64 },
    /// Speed of the next plays of the sound (1 unchanged, 2 an octave higher).
    SetSoundPitch { id: u64, pitch: f32 },
    /// Where the next plays of the sound are heard: -1 on the left, 1 on the right.
    SetSoundPan { id: u64, pan: f32 },
    /// Brings the volume of the music to `volume` over `seconds`.
    FadeMusic { volume: f32, seconds: f32 },
    /// Moves the music to `seconds` from its start.
    SeekMusic(f32),
    /// Plays the sound as the music, replacing the previous one.
    PlayMusic { id: u64, looping: bool, volume: f32 },
    StopMusic,
    PauseMusic,
    ResumeMusic,
    SetMusicVolume(f32),
    /// Volume multiplying every sound and the music.
    SetMasterVolume(f32),
    /// The current application is paused: its sounds stop and its music waits.
    SuspendApp,
    /// The application suspended last is resumed (the current one has closed and
    /// stopped its sounds): its music and volume come back.
    ResumeApp,
    /// Volume of the next plays of the sound.
    SetSoundVolume { id: u64, volume: f32 },
    /// Group whose volume the next plays of the sound follow.
    SetSoundGroup { id: u64, group: ApicaSoundGroup },
    SetGroupVolume { group: ApicaSoundGroup, volume: f32 },
    /// Plays the sound as the music, the previous music fading out while it fades in.
    CrossfadeMusic { id: u64, seconds: f32, looping: bool, volume: f32 },
    /// The music goes back to `start` when it reaches `end` (seconds), `end` being zero for
    /// its end.
    SetMusicLoop { start: f32, end: f32 },
    /// A sound made of a wave.
    PlayTone { frequency: f32, seconds: f32, wave: ApicaWave, volume: f32 },
    /// Effect on every sound and the music, `amount` from 0 to 1.
    SetAudioEffect { effect: ApicaAudioEffect, amount: f32 },
}
