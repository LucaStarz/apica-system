//! The spritesheets, the images, the canvases and the shaders.

use std::sync::Arc;
use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::constants::graphics::shader_params::{SHADER_COLOR_COUNT, SHADER_FLOAT_COUNT};
use apica_common::operations::builtins::functions::{
    arg, argb_value, extract_color, extract_f64, extract_str, extract_u64, uint_value,
};
use apica_common::operations::builtins::geometry::float_list;
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::Value;
use crate::host::Host;
use crate::host::render::images::Picture;
use crate::host::render::polygon::triangulate;
use crate::host::types::{NO_TINT, RenderCommand};
use super::arguments::{
    boolean, clamp_dimension, color, extract_bool, finite, invalid, list_items, null, points,
    shape_lengths, string, uint,
};
use super::camera::visible_world;
use super::files::file_error;

/// The spritesheets, and what is drawn from them.
pub(super) fn sprite_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    match bytecode {

        B::LoadSpritesheet2D => {
            let path = extract_str(arg(args, 0, "LoadSpritesheet2D")?, "LoadSpritesheet2D")?;
            let cols = extract_u64(arg(args, 1, "LoadSpritesheet2D")?, "LoadSpritesheet2D")?;
            let rows = extract_u64(arg(args, 2, "LoadSpritesheet2D")?, "LoadSpritesheet2D")?;
            let id = host.load_spritesheet_2d(path, cols, rows).ok_or_else(|| {
                Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!(
                        "Invalid spritesheet `{path}` ({cols}x{rows}) in `APICA::LoadSpritesheet2D`"
                    ),
                )
            })?;
            Ok(Element::init(Value::UnsignedInteger(Some(id))))
        }
        B::UnloadSpritesheet2D => {
            let id = extract_u64(arg(args, 0, "UnloadSpritesheet2D")?, "UnloadSpritesheet2D")?;
            host.unload_spritesheet_2d(id);
            Ok(Element::init(Value::Null))
        }
        B::DrawSprite2DAt => {
            let id = extract_u64(arg(args, 0, "DrawSprite2DAt")?, "DrawSprite2DAt")?;
            let frame = extract_u64(arg(args, 1, "DrawSprite2DAt")?, "DrawSprite2DAt")?;
            let x = extract_f64(arg(args, 2, "DrawSprite2DAt")?, "DrawSprite2DAt")?;
            let y = extract_f64(arg(args, 3, "DrawSprite2DAt")?, "DrawSprite2DAt")?;
            host.draw_sprite_2d_at(id, frame, x, y);
            Ok(Element::init(Value::Null))
        }
        B::DrawSprite2DScaledAt => {
            let id = extract_u64(arg(args, 0, "DrawSprite2DScaledAt")?, "DrawSprite2DScaledAt")?;
            let frame = extract_u64(arg(args, 1, "DrawSprite2DScaledAt")?, "DrawSprite2DScaledAt")?;
            let [x, y, width, height] =
                shape_lengths(args, 2, 2, ["x", "y", "width", "height"], "DrawSprite2DScaledAt")?;
            host.draw_sprite_2d_scaled_at(id, frame, x, y, width, height);
            Ok(Element::init(Value::Null))
        }
        B::GetSpritesheet2DColumns => {
            let id = extract_u64(arg(args, 0, "GetSpritesheet2DColumns")?, "GetSpritesheet2DColumns")?;
            Ok(Element::init(Value::UnsignedInteger(Some(
                host.get_spritesheet_2d_columns(id),
            ))))
        }
        B::GetSpritesheet2DRows => {
            let id = extract_u64(arg(args, 0, "GetSpritesheet2DRows")?, "GetSpritesheet2DRows")?;
            Ok(Element::init(Value::UnsignedInteger(Some(
                host.get_spritesheet_2d_rows(id),
            ))))
        }
        B::GetSpritesheet2DFrames => {
            let id = extract_u64(arg(args, 0, "GetSpritesheet2DFrames")?, "GetSpritesheet2DFrames")?;
            Ok(Element::init(Value::UnsignedInteger(Some(
                host.get_spritesheet_2d_frames(id),
            ))))
        }

        B::DrawSprite2DExAt => {
            let name = "DrawSprite2DExAt";
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let frame = extract_u64(arg(args, 1, name)?, name)?;
            let [x, y, width, height] = shape_lengths(args, 2, 2, ["x", "y", "width", "height"], name)?;
            let rotation = extract_f64(arg(args, 6, name)?, name)?;
            let flip_x = extract_bool(arg(args, 7, name)?, name)?;
            let flip_y = extract_bool(arg(args, 8, name)?, name)?;
            let tint = extract_color(arg(args, 9, name)?, name)?;
            host.draw_sprite_2d_ex_at(id, frame, (x, y), (width, height), rotation, (flip_x, flip_y), tint);
            Ok(Element::init(Value::Null))
        }
        B::DrawTilemapAt => {
            let name = "DrawTilemapAt";
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let items = list_items(arg(args, 1, name)?, "tiles", name)?;
            let columns = extract_u64(arg(args, 2, name)?, name)?;
            let [x, y, tile_width, tile_height] =
                shape_lengths(args, 3, 2, ["x", "y", "tile_width", "tile_height"], name)?;
            let invalid = |reason: String| {
                Signal::error(errors::ARGUMENT_ERROR, format!("Invalid tiles in `APICA::{name}`: {reason}"))
            };
            if columns == 0 {
                return Err(invalid("expected at least one column".to_string()));
            }
            if !(items.len() as u64).is_multiple_of(columns) {
                return Err(invalid(format!("{} tiles do not fill rows of {columns}", items.len())));
            }
            // The columns fit: the list holds at least as many tiles, or none.
            let Some(columns) = u32::try_from(columns).ok().filter(|_| !items.is_empty()) else {
                return Ok(Element::init(Value::Null));
            };
            let mut tiles = Vec::with_capacity(items.len());
            for item in items {
                let frame = match item {
                    Value::Integer(Some(v)) => i32::try_from(*v).unwrap_or(-1),
                    Value::UnsignedInteger(Some(v)) => i32::try_from(*v).unwrap_or(-1),
                    _ => return Err(invalid("expected integers".to_string())),
                };
                tiles.push(frame);
            }
            host.draw_tilemap(id, tiles, columns, (x, y), (tile_width, tile_height));
            Ok(Element::init(Value::Null))
        }
        B::DrawSprite2DRegionAt => {
            let name = "DrawSprite2DRegionAt";
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let [sx, sy, sw, sh] =
                shape_lengths(args, 1, 2, ["source_x", "source_y", "source_width", "source_height"], name)?;
            let [x, y, width, height] = shape_lengths(args, 5, 2, ["x", "y", "width", "height"], name)?;
            host.draw_sprite_region(id, [sx, sy, sw, sh], (x, y), (width, height));
            Ok(Element::init(Value::Null))
        }
        _ => unreachable!("routed by the caller"),
    }
}

/// The canvases and the shaders.
pub(super) fn canvas_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    match bytecode {

        B::LoadShader => {
            let vp = match &arg(args, 0, "LoadShader")?.value {
                Value::Null | Value::String(None) => None,
                Value::String(Some(s)) => Some(s.as_ref()),
                _ => {
                    return Err(Signal::error(
                        errors::ARGUMENT_ERROR,
                        "Invalid vertex_path in LoadShader",
                    ));
                }
            };
            let fp = match &arg(args, 1, "LoadShader")?.value {
                Value::Null | Value::String(None) => None,
                Value::String(Some(s)) => Some(s.as_ref()),
                _ => {
                    return Err(Signal::error(
                        errors::ARGUMENT_ERROR,
                        "Invalid fragment_path in LoadShader",
                    ));
                }
            };
            let id = host.load_shader(vp, fp).map_err(|reason| {
                Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("{reason} in `APICA::LoadShader`"),
                )
            })?;
            Ok(Element::init(Value::UnsignedInteger(Some(id))))
        }
        B::UnloadShader => {
            let id = extract_u64(arg(args, 0, "UnloadShader")?, "UnloadShader")?;
            host.unload_shader(id);
            Ok(Element::init(Value::Null))
        }
        B::UseShader => {
            let id = extract_u64(arg(args, 0, "UseShader")?, "UseShader")?;
            if !host.use_shader(id) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Unknown shader `{id}` in `APICA::UseShader`"),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        B::CreateCanvas => {
            let width = extract_u64(arg(args, 0, "CreateCanvas")?, "CreateCanvas")?;
            let height = extract_u64(arg(args, 1, "CreateCanvas")?, "CreateCanvas")?;
            let id = host
                .create_canvas(clamp_dimension(width), clamp_dimension(height))
                .map_err(|reason| canvas_error(reason, "CreateCanvas"))?;
            uint_value(id)
        }
        B::UnloadCanvas => {
            host.unload_canvas(extract_u64(arg(args, 0, "UnloadCanvas")?, "UnloadCanvas")?);
            Ok(Element::init(Value::Null))
        }
        B::BeginCanvas => {
            let id = extract_u64(arg(args, 0, "BeginCanvas")?, "BeginCanvas")?;
            host.begin_canvas(id).map_err(|reason| canvas_error(reason, "BeginCanvas"))?;
            Ok(Element::init(Value::Null))
        }
        B::EndCanvas => {
            host.end_canvas();
            Ok(Element::init(Value::Null))
        }
        B::ClearCanvas => {
            let id = extract_u64(arg(args, 0, "ClearCanvas")?, "ClearCanvas")?;
            let color = extract_color(arg(args, 1, "ClearCanvas")?, "ClearCanvas")?;
            host.clear_canvas(id, color).map_err(|reason| canvas_error(reason, "ClearCanvas"))?;
            Ok(Element::init(Value::Null))
        }
        B::DrawCanvasAt => {
            let id = extract_u64(arg(args, 0, "DrawCanvasAt")?, "DrawCanvasAt")?;
            let x = extract_f64(arg(args, 1, "DrawCanvasAt")?, "DrawCanvasAt")?;
            let y = extract_f64(arg(args, 2, "DrawCanvasAt")?, "DrawCanvasAt")?;
            host.draw_canvas(id, (x, y), None, 0.0, (false, false), NO_TINT)
                .map_err(|reason| canvas_error(reason, "DrawCanvasAt"))?;
            Ok(Element::init(Value::Null))
        }
        B::DrawCanvasExAt => {
            let name = "DrawCanvasExAt";
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let [x, y, width, height] = shape_lengths(args, 1, 2, ["x", "y", "width", "height"], name)?;
            let rotation = extract_f64(arg(args, 5, name)?, name)?;
            let flip_x = extract_bool(arg(args, 6, name)?, name)?;
            let flip_y = extract_bool(arg(args, 7, name)?, name)?;
            let tint = extract_color(arg(args, 8, name)?, name)?;
            host.draw_canvas(id, (x, y), Some((width, height)), rotation, (flip_x, flip_y), tint)
                .map_err(|reason| canvas_error(reason, name))?;
            Ok(Element::init(Value::Null))
        }

        B::SetShaderFloat | B::SetShaderColor => {
            let (name, count) = if bytecode == B::SetShaderFloat {
                ("SetShaderFloat", SHADER_FLOAT_COUNT)
            } else {
                ("SetShaderColor", SHADER_COLOR_COUNT)
            };
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let index = extract_u64(arg(args, 1, name)?, name)?;
            if index >= count {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid index `{index}` in `APICA::{name}`: expected 0 to {}", count - 1),
                ));
            }
            let known = if bytecode == B::SetShaderFloat {
                let value = extract_f64(arg(args, 2, name)?, name)?;
                // Shaders compute on 32 bits.
                if !(value as f32).is_finite() {
                    return Err(Signal::error(
                        errors::ARGUMENT_ERROR,
                        format!("Invalid value `{value}` in `APICA::{name}`: expected a finite 32-bit number"),
                    ));
                }
                host.set_shader_float(id, index as usize, value)
            } else {
                host.set_shader_color(id, index as usize, extract_color(arg(args, 2, name)?, name)?)
            };
            if !known {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Unknown shader `{id}` in `APICA::{name}`: load it with `APICA::LoadShader`"),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        _ => unreachable!("routed by the caller"),
    }
}

/// An error of a canvas builtin.
pub(crate) fn canvas_error(reason: impl std::fmt::Display, func_name: &str) -> Signal {
    Signal::error(errors::ARGUMENT_ERROR, format!("{reason} in `APICA::{func_name}`"))
}

/// Most tiles of `APICA::DrawTiledBackground`.
const MAX_BACKGROUND_TILES: f64 = 65_536.0;

fn unknown_spritesheet(id: u64, name: &str) -> Signal {
    Signal::error(
        errors::ARGUMENT_ERROR,
        format!("Unknown spritesheet `{id}` in `APICA::{name}`: load it with `APICA::LoadSpritesheet2D`"),
    )
}

/// The image of a spritesheet and the rectangle of one of its frames.
pub(super) fn frame_of(host: &mut dyn Host, sheet: u64, frame: u64, name: &str) -> Result<(Arc<Picture>, [u32; 4]), Signal> {
    let picture = host.picture(sheet).ok_or_else(|| unknown_spritesheet(sheet, name))?;
    let (columns, rows) = (host.get_spritesheet_2d_columns(sheet), host.get_spritesheet_2d_rows(sheet));
    let rect = picture
        .frame_rect(columns, rows, frame)
        .ok_or_else(|| invalid("frame", format!("the spritesheet `{sheet}` has no frame {frame}"), name))?;
    Ok((picture, rect))
}

/// The frame as an image of its own.
pub(super) fn crop(picture: &Picture, [x, y, width, height]: [u32; 4]) -> Picture {
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for row in y..y + height {
        let start = (row as usize * picture.width as usize + x as usize) * 4;
        pixels.extend_from_slice(&picture.pixels[start..start + width as usize * 4]);
    }
    Picture { width, height, pixels }
}

/// Parts of images, batches of sprites, and the images an application creates.
pub(super) fn image_functions(bytecode: BuiltinFunctionBytecode, args: &[Element], host: &mut dyn Host) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    let name = &format!("{bytecode:?}");
    match bytecode {
        B::DrawNineSliceAt => {
            let (sheet, frame) = (uint(args, 0, name)?, uint(args, 1, name)?);
            let [x, y, width, height, border] = shape_lengths(args, 2, 2, ["x", "y", "width", "height", "border"], name)?;
            let (_, [fx, fy, fw, fh]) = frame_of(host, sheet, frame, name)?;
            let (fx, fy, fw, fh) = (f64::from(fx), f64::from(fy), f64::from(fw), f64::from(fh));
            let border = border.min(fw / 2.0).min(fh / 2.0).min(width / 2.0).min(height / 2.0);
            let source_x = [fx, fx + border, fx + fw - border, fx + fw];
            let source_y = [fy, fy + border, fy + fh - border, fy + fh];
            let drawn_x = [x, x + border, x + width - border, x + width];
            let drawn_y = [y, y + border, y + height - border, y + height];
            for row in 0..3 {
                for column in 0..3 {
                    let source = [source_x[column], source_y[row], source_x[column + 1] - source_x[column], source_y[row + 1] - source_y[row]];
                    let size = (drawn_x[column + 1] - drawn_x[column], drawn_y[row + 1] - drawn_y[row]);
                    if source[2] > 0.0 && source[3] > 0.0 && size.0 > 0.0 && size.1 > 0.0 {
                        host.draw_sprite_region(sheet, source, (drawn_x[column], drawn_y[row]), size);
                    }
                }
            }
            null()
        }
        B::DrawTexturedPolygonAt => {
            let (sheet, frame) = (uint(args, 0, name)?, uint(args, 1, name)?);
            let corners: Vec<[f32; 2]> = points(args, 2, name)?.into_iter().map(|(x, y)| [x as f32, y as f32]).collect();
            let tint = color(args, 3, name)?;
            let parts = triangulate(&corners).map_err(|reason| invalid("polygon", reason, name))?;
            let (min_x, max_x) = corners.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
            let (min_y, max_y) = corners.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
            if !parts.is_empty() {
                host.push_render_command(RenderCommand::DrawTexturedTriangles {
                    spritesheet: sheet,
                    frame,
                    triangles: parts.into_iter().map(|(triangle, _)| triangle).collect(),
                    bounds: [min_x, min_y, max_x - min_x, max_y - min_y],
                    tint,
                });
            }
            null()
        }
        B::DrawSpriteBatch => {
            let sheet = uint(args, 0, name)?;
            let numbers = float_list(arg(args, 1, name)?, "sprites", name)?;
            if numbers.len() % 3 != 0 || numbers.iter().any(|v| !v.is_finite()) {
                return Err(invalid("sprites", "expected a frame, an x and a y for each sprite", name));
            }
            for sprite in numbers.chunks(3) {
                if sprite[0] < 0.0 || sprite[0].fract() != 0.0 {
                    return Err(invalid("sprites", format!("the frame `{}` is not a whole number", sprite[0]), name));
                }
                host.draw_sprite_2d_at(sheet, sprite[0] as u64, sprite[1], sprite[2]);
            }
            null()
        }
        B::DrawTiledBackground => {
            let (sheet, frame) = (uint(args, 0, name)?, uint(args, 1, name)?);
            let offset = (finite(args, 2, "x offset", name)?, finite(args, 3, "y offset", name)?);
            let (_, [_, _, fw, fh]) = frame_of(host, sheet, frame, name)?;
            let (fw, fh) = (f64::from(fw), f64::from(fh));
            let [x, y, width, height] = visible_world(host);
            let left = ((x - offset.0) / fw).floor() * fw + offset.0;
            let top = ((y - offset.1) / fh).floor() * fh + offset.1;
            let columns = ((x + width - left) / fw).ceil().max(1.0);
            let rows = ((y + height - top) / fh).ceil().max(1.0);
            if columns * rows > MAX_BACKGROUND_TILES {
                return Err(invalid("background", "its frame is too small for the screen", name));
            }
            let tiles = vec![frame as i32; (columns * rows) as usize];
            host.draw_tilemap(sheet, tiles, columns as u32, (left, top), (fw, fh));
            null()
        }
        B::GetPixelColor => {
            let (sheet, x, y) = (uint(args, 0, name)?, uint(args, 1, name)?, uint(args, 2, name)?);
            let picture = host.picture(sheet).ok_or_else(|| unknown_spritesheet(sheet, name))?;
            match picture.pixel(x, y) {
                Some(pixel) => argb_value(pixel),
                None => Ok(Element::init(Value::UnsignedInteger(None))),
            }
        }
        B::GetCanvasPixelColor => {
            let (canvas, x, y) = (uint(args, 0, name)?, uint(args, 1, name)?, uint(args, 2, name)?);
            match host.canvas_pixel(canvas, x, y).map_err(|reason| canvas_error(reason, name))? {
                Some(pixel) => argb_value(pixel),
                None => Ok(Element::init(Value::UnsignedInteger(None))),
            }
        }
        B::SaveCanvas => {
            let canvas = uint(args, 0, name)?;
            host.save_canvas(canvas, string(args, 1, name)?).map_err(|reason| file_error(reason, name))?;
            null()
        }
        B::CreateImage => {
            let width = u32::try_from(uint(args, 0, name)?).unwrap_or(u32::MAX);
            let height = u32::try_from(uint(args, 1, name)?).unwrap_or(u32::MAX);
            uint_value(host.create_image(width, height).map_err(|reason| invalid("image", reason, name))?)
        }
        B::SetImagePixel => {
            let (image, x, y) = (uint(args, 0, name)?, uint(args, 1, name)?, uint(args, 2, name)?);
            let color = color(args, 3, name)?;
            let picture = host.app_extras_mut().images.get_mut(&image).ok_or_else(|| {
                invalid("image", format!("unknown image `{image}`: create it with `APICA::CreateImage`"), name)
            })?;
            let (width, height) = (picture.width, picture.height);
            if !picture.set_pixel(x, y, color) {
                return Err(Signal::error(
                    errors::INDEX_OUT_OF_BOUNDS_ERROR,
                    format!("Pixel ({x}, {y}) outside the image `{image}` of {width}x{height} in `APICA::{name}`"),
                ));
            }
            null()
        }
        B::UpdateImage => {
            host.update_image(uint(args, 0, name)?).map_err(|reason| invalid("image", reason, name))?;
            null()
        }
        B::SetTextureFilter => {
            let (id, smooth) = (uint(args, 0, name)?, boolean(args, 1, name)?);
            // Only the owner of a spritesheet may change it.
            if host.get_spritesheet_2d_frames(id) > 0 {
                host.push_render_command(RenderCommand::SetTextureFilter { id, smooth });
            }
            null()
        }
        _ => unreachable!("routed by the caller"),
    }
}
