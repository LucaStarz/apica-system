use apica_common::constants::graphics::blend_mode::ApicaBlendMode;
use crate::graphics::fonts::glyph_cache::CachedGlyph;
use crate::host::{Camera, Shape, ShapeKind};
use crate::host::types::{Clip, Gradient};
use super::instances::{
    Content, DrawState, SpriteInstance, TargetSpace, cut_region, place_glyph, push_shape,
    push_sprite, shape_instance, tint_fade, triangle_box, turned_around, visible_cells,
};
use super::shaders::{BUILTIN_SHADER, ParamSnapshots, SHADER_PRELUDE, SHAPE_SHADER, ShaderParams};
use super::textures::rgba_rows;

/// Validates a WGSL module as the renderer builds it (prelude first).
fn validate(source: &str) {
    let module = naga::front::wgsl::parse_str(&format!("{SHADER_PRELUDE}\n{source}"))
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::default())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{e:?}"));
}

#[test]
fn builtin_shaders_are_valid() {
    validate(BUILTIN_SHADER);
    validate(SHAPE_SHADER);
    // An application shader reading its parameters.
    validate(
        "@fragment fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
                return mix(textureSample(t_diffuse, s_diffuse, in.uv), shader_color(1), shader_float(0));
            }",
    );
}

#[test]
fn shader_parameters() {
    // The layout of `ShaderParams` in the prelude: four then eight `vec4<f32>`.
    assert_eq!(std::mem::size_of::<ShaderParams>(), (4 + 8) * 16);
    let mut params = ParamSnapshots::new();
    assert_eq!(params.index_for(7), 0, "zeros until a parameter is given");
    params.change(7).floats[2] = 1.5;
    assert_eq!((params.index_for(7), params.index_for(7), params.index_for(8)), (1, 1, 0));
    params.change(7).colors[0] = [1.0; 4];
    assert_eq!(params.index_for(7), 2, "the draws before the change keep the old values");
    assert_eq!(params.used[1].colors[0], [0.0; 4]);
    assert_eq!((params.used[2].floats[2], params.used[2].colors[0]), (1.5, [1.0; 4]));
    // The values stay from one frame to the next, until the shader is unloaded.
    params.begin_frame();
    assert_eq!(params.index_for(7), 1);
    assert_eq!(params.used[1].floats[2], 1.5);
    params.forget(7);
    assert_eq!(params.index_for(7), 0);
}

#[test]
fn tilemap_cells_on_the_screen() {
    // 100 cells of 16 pixels on a screen of 320.
    let cells = |origin| visible_cells(origin, 16.0, 100, (0.0, 320.0));
    assert_eq!(cells(0.0), 0..21, "the visible cells and one more");
    assert_eq!(cells(-160.0), 9..31);
    assert_eq!(cells(-8.0), 0..22);
    assert_eq!(cells(5000.0), 0..0);
    assert_eq!(cells(-5000.0).len(), 0);
    assert_eq!(visible_cells(0.0, 16.0, 5, (-40.0, 360.0)), 0..5);
    // Sizes that draw nothing.
    for tile in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(visible_cells(0.0, tile, 5, (0.0, 320.0)), 0..0);
    }
    assert_eq!(visible_cells(f64::NAN, 16.0, 5, (0.0, 320.0)), 0..0);
}

#[test]
fn regions_of_an_image() {
    let image = (64.0, 32.0);
    let cut = |source, dest| cut_region(source, dest, image);
    assert_eq!(
        cut([16.0, 8.0, 32.0, 16.0], [10.0, 20.0, 64.0, 32.0]),
        Some(([0.25, 0.25, 0.5, 0.5], [10.0, 20.0, 64.0, 32.0]))
    );
    // What sticks out of the image is not drawn, the rest stays in place.
    assert_eq!(
        cut([-16.0, 0.0, 32.0, 32.0], [0.0, 0.0, 64.0, 32.0]),
        Some(([0.0, 0.0, 0.25, 1.0], [32.0, 0.0, 32.0, 32.0]))
    );
    assert_eq!(cut([48.0, 0.0, 32.0, 32.0], [0.0, 0.0, 32.0, 32.0]), Some(([0.75, 0.0, 0.25, 1.0], [0.0, 0.0, 16.0, 32.0])));
    for source in [[64.0, 0.0, 8.0, 8.0], [0.0, 0.0, 0.0, 8.0], [-8.0, 0.0, 8.0, 8.0], [f32::NAN, 0.0, f32::NAN, 8.0]] {
        assert_eq!(cut(source, [0.0, 0.0, 8.0, 8.0]), None, "{source:?}");
    }
}

#[test]
fn gradient_instances() {
    let shade = |from, to, vertical| Shape::shaded(1.0, 2.0, 30.0, 40.0, from, Gradient { to, vertical });
    let (red, clear) = ((255, 0, 0, 255), (0, 128, 255, 0));
    let down = shape_instance(&shade(red, clear, true), true).unwrap();
    assert_eq!(down.color, [1.0, 0.0, 0.0, 1.0]);
    // Kept in sRGB, the shader converts the mix.
    assert_eq!(down.corners_ab, [0.0, 128.0 / 255.0, 1.0, 0.0]);
    assert_eq!(down.corner_c, [0.0, 1.0, 0.0, 1.0]);
    assert_eq!(shape_instance(&shade(red, clear, false), false).unwrap().corner_c, [1.0, 0.0, 0.0, 0.0]);
    assert!(shape_instance(&shade(clear, red, true), false).is_some(), "from nothing to a colour");
    assert!(shape_instance(&shade(clear, clear, true), false).is_none());
}

#[test]
fn screenshot_pixels() {
    // Two rows of one pixel, padded to 8 bytes.
    let data = [1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8, 0, 0, 0, 0];
    assert_eq!(rgba_rows(&data, 1, 8, false), [1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(rgba_rows(&data, 1, 8, true), [3, 2, 1, 4, 7, 6, 5, 8]);
}

#[test]
fn textured_triangles() {
    let (rect, corners) = triangle_box(&[[10.0, 10.0], [30.0, 10.0], [10.0, 20.0]]).unwrap();
    assert_eq!(rect, [10.0, 10.0, 20.0, 10.0]);
    assert_eq!(corners, [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
    assert!(triangle_box(&[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]).is_some_and(|(r, _)| r[2] > 0.0));
    assert!(triangle_box(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]).is_none());
    let sprite = SpriteInstance::triangle([0.0; 4], [0.0; 4], 0.0, corners);
    assert_eq!(sprite.triangle_ab, [0, 0, u16::MAX, 0]);
    assert_eq!(sprite.triangle_c, [0, u16::MAX, u16::MAX, 0]);
}

#[test]
fn turned_text() {
    let glyph = SpriteInstance::turned([10.0, -1.0, 2.0, 2.0], [0.0; 4], 0.0);
    // A quarter turn around the origin: from the right to below.
    let turned = turned_around(glyph, (0.0, 0.0), std::f32::consts::FRAC_PI_2);
    assert!((turned.pos_size[0] - -1.0).abs() < 1e-5 && (turned.pos_size[1] - 10.0).abs() < 1e-5);
    assert_eq!(turned.params[0], std::f32::consts::FRAC_PI_2);
}

#[test]
fn shape_instances() {
    let red = (255, 0, 0, 255);
    let rect = shape_instance(&Shape::boxed(ShapeKind::Rectangle, 1.0, 2.0, 3.0, 4.0, red), false).unwrap();
    assert_eq!(rect.rect, [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(rect.color, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(rect.params, [0.0, 0.0, 0.0, 0.0]);

    let ring = shape_instance(&Shape::ellipse(10.0, 10.0, 5.0, 2.0, red).outlined(1.5), false).unwrap();
    assert_eq!(ring.rect, [5.0, 8.0, 10.0, 4.0]);
    assert_eq!(ring.params, [1.0, 1.0, 1.5, 0.0]);

    // A vertical line: a rectangle as long as the segment, turned a quarter turn.
    let line = shape_instance(&Shape::line(0.0, 0.0, 0.0, 10.0, 2.0, red), false).unwrap();
    assert_eq!(line.rect, [-5.0, 4.0, 10.0, 2.0]);
    assert!((line.params[3] - std::f32::consts::FRAC_PI_2).abs() < 1e-6);

    // sRGB surfaces take linear values.
    let grey = shape_instance(&Shape::boxed(ShapeKind::Rectangle, 0.0, 0.0, 1.0, 1.0, (128, 255, 0, 255)), true).unwrap();
    assert!((grey.color[0] - 0.2158).abs() < 1e-3 && grey.color[1] == 1.0 && grey.color[2] == 0.0);

    // Shapes that cover nothing are dropped.
    assert!(shape_instance(&Shape::ellipse(0.0, 0.0, 0.0, 3.0, red), false).is_none());
    assert!(shape_instance(&Shape::boxed(ShapeKind::Rectangle, f32::NAN, 0.0, 1.0, 1.0, red), false).is_none());
    assert!(shape_instance(&Shape::line(1.0, 1.0, 1.0, 1.0, 2.0, red), false).is_none());
    assert!(shape_instance(&Shape::ellipse(0.0, 0.0, 3.0, 3.0, red).outlined(0.0), false).is_none());
    assert!(shape_instance(&Shape::boxed(ShapeKind::Rectangle, 0.0, 0.0, 1.0, 1.0, (255, 0, 0, 0)), false).is_none());
}

#[test]
fn translucent_shapes_keep_their_alpha() {
    let half = shape_instance(&Shape::boxed(ShapeKind::Rectangle, 0.0, 0.0, 1.0, 1.0, (0, 0, 255, 51)), true).unwrap();
    assert_eq!(half.color, [0.0, 0.0, 1.0, 0.2]);
}

#[test]
fn triangle_instances() {
    let white = (255, 255, 255, 255);
    let tri = shape_instance(&Shape::triangle([[10.0, 10.0], [20.0, 10.0], [10.0, 30.0]], white), false).unwrap();
    // The box holds the corners with a margin of one pixel.
    assert_eq!(tri.rect, [9.0, 9.0, 12.0, 22.0]);
    assert_eq!(tri.params[0], 2.0);
    assert_eq!(tri.corners_ab, [1.0, 1.0, 11.0, 1.0]);
    assert_eq!(tri.corner_c, [1.0, 21.0, 0.0, 0.0]);
    let outlined = Shape::triangle([[0.0, 0.0], [4.0, 0.0], [0.0, 4.0]], white).outlined(1.0);
    assert_eq!(shape_instance(&outlined, false).unwrap().params[1..3], [1.0, 1.0]);

    // Flat triangles cover nothing.
    let flat = Shape::triangle([[0.0, 0.0], [5.0, 5.0], [10.0, 10.0]], white);
    assert!(flat.is_flat());
    assert!(shape_instance(&flat, false).is_none());
    assert!(shape_instance(&Shape::triangle([[1.0, 1.0]; 3], white), false).is_none());
}

#[test]
fn shapes_through_the_camera() {
    let camera = Camera::centred_on(100.0, 50.0, 2.0, (400, 300));
    assert_eq!(camera.to_screen(100.0, 50.0), (200.0, 150.0));
    assert_eq!(camera.to_world(200.0, 150.0), (100.0, 50.0));
    assert_eq!(camera.to_world(0.0, 0.0), (0.0, -25.0));

    let rect = Shape::boxed(ShapeKind::Rectangle, 100.0, 50.0, 10.0, 5.0, (0, 0, 0, 255)).outlined(1.0);
    let seen = rect.through(&camera);
    assert_eq!((seen.x, seen.y, seen.width, seen.height, seen.outline), (200.0, 150.0, 20.0, 10.0, Some(2.0)));
    let tri = Shape::triangle([[0.0, 0.0], [2.0, 0.0], [0.0, 2.0]], (0, 0, 0, 255)).through(&camera);
    assert_eq!(tri.points, [[2.0, 2.0], [6.0, 2.0], [2.0, 6.0]]);
    assert_eq!(rect.through(&Camera::IDENTITY), rect);
}

#[test]
fn rounded_rectangles() {
    let white = (255, 255, 255, 255);
    let card = shape_instance(&Shape::rounded(0.0, 0.0, 40.0, 20.0, 6.0, white), false).unwrap();
    assert_eq!(card.params[0], 0.0);
    assert_eq!(card.corner_c[2], 6.0);
    // At most half the smaller side: a pill.
    let pill = shape_instance(&Shape::rounded(0.0, 0.0, 40.0, 20.0, 99.0, white), false).unwrap();
    assert_eq!(pill.corner_c[2], 10.0);
    assert!(shape_instance(&Shape::rounded(0.0, 0.0, 4.0, 4.0, -1.0, white), false).is_none());
    // The camera scales the corners too.
    let camera = Camera { zoom: 2.0, ..Camera::IDENTITY };
    assert_eq!(Shape::rounded(0.0, 0.0, 40.0, 20.0, 6.0, white).through(&camera).radius, 12.0);
}

#[test]
fn clips_as_scissors() {
    // A 320x180 application in a 1000x360 window: twice as big, centred.
    let space = TargetSpace { scale: (2.0, 2.0), offset: (180.0, 0.0), size: (1000, 360) };
    let clip = |x, y, width, height| Some(Clip { x, y, width, height });
    assert_eq!(space.scissor(None), Some([0, 0, 1000, 360]));
    assert_eq!(space.scissor(clip(10.0, 20.0, 30.0, 40.0)), Some([200, 40, 60, 80]));
    // Cut to the target; nothing is left of an empty clip or one out of it.
    assert_eq!(space.scissor(clip(-500.0, 170.0, 5000.0, 50.0)), Some([0, 340, 1000, 20]));
    assert_eq!(space.scissor(clip(0.0, 0.0, 0.0, 10.0)), None);
    assert_eq!(space.scissor(clip(0.0, 400.0, 10.0, 10.0)), None);
    assert_eq!(space.scissor(clip(f64::NAN, 0.0, 10.0, 10.0)), None);
    assert_eq!(space.scissor(clip(f64::NEG_INFINITY, 0.0, f64::INFINITY, 10.0)), None);
}

#[test]
fn draw_calls_share_their_state() {
    let plain = DrawState::default();
    let glow = DrawState { blend: ApicaBlendMode::Additive, ..plain };
    let mut batches = Vec::new();
    push_shape(&mut batches, plain, 0);
    push_shape(&mut batches, plain, 1);
    push_shape(&mut batches, glow, 2);
    push_sprite(&mut batches, glow, (0, 0), 1, 0);
    push_sprite(&mut batches, glow, (0, 0), 1, 1);
    push_sprite(&mut batches, plain, (0, 0), 1, 2);
    // The same shader with other parameters.
    push_sprite(&mut batches, plain, (4, 1), 1, 3);
    push_sprite(&mut batches, plain, (4, 2), 1, 4);
    let contents: Vec<_> = batches.iter().map(|b| (b.content.clone(), b.state.blend)).collect();
    assert_eq!(
        contents,
        [
            (Content::Shapes(0..2), ApicaBlendMode::Alpha),
            (Content::Shapes(2..3), ApicaBlendMode::Additive),
            (Content::Sprites { shader: 0, params: 0, sheet: 1, range: 0..2 }, ApicaBlendMode::Additive),
            (Content::Sprites { shader: 0, params: 0, sheet: 1, range: 2..3 }, ApicaBlendMode::Alpha),
            (Content::Sprites { shader: 4, params: 1, sheet: 1, range: 3..4 }, ApicaBlendMode::Alpha),
            (Content::Sprites { shader: 4, params: 2, sheet: 1, range: 4..5 }, ApicaBlendMode::Alpha),
        ]
    );
}

#[test]
fn shapes_through_a_turned_camera() {
    use std::f64::consts::FRAC_PI_2;
    let setup = crate::host::CameraSetup { view: Some((100.0, 50.0, 2.0)), angle: FRAC_PI_2, ..Default::default() };
    let camera = setup.camera((400, 300));
    let white = (255, 255, 255, 255);
    let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
    // The world turns the other way around the centre of the screen.
    let rect = Shape::boxed(ShapeKind::Rectangle, 100.0, 50.0, 20.0, 10.0, white).through(&camera);
    assert!(near(rect.x, 190.0) && near(rect.y, 120.0) && near(rect.width, 40.0) && near(rect.height, 20.0), "{rect:?}");
    assert!(near(rect.angle, -FRAC_PI_2 as f32));
    let part = Shape::polygon_part([[100.0, 50.0], [110.0, 50.0], [100.0, 60.0]], 5, white).through(&camera);
    assert_eq!((part.angle, part.inner_edges), (0.0, 5));
    let corners = part.points.map(|[x, y]| [x + part.x, y + part.y]);
    for (corner, expected) in corners.iter().zip([[200.0, 150.0], [200.0, 130.0], [220.0, 150.0]]) {
        assert!(near(corner[0], expected[0]) && near(corner[1], expected[1]), "{corners:?}");
    }
}

#[test]
fn glyph_places() {
    let glyph = CachedGlyph { page: 1, region: [0, 0, 12, 14], offset: (-1.0, -11.0) };
    let camera = Camera::IDENTITY;
    // Twice as many physical pixels, after bars of 3 pixels: on whole pixels.
    let space = [(2.0, 2.0), (3.0, 0.0)];
    let drawn = place_glyph(&glyph, 20, (10.1, 30.2), 10.0, camera, space);
    assert_eq!(drawn, [9.5, 24.5, 6.0, 7.0]);
    // Stretched when it is drawn bigger than it is rasterized.
    let big = place_glyph(&glyph, 256, (0.0, 0.0), 512.0, camera, [(1.0, 1.0), (0.0, 0.0)]);
    assert_eq!(big, [-2.0, -22.0, 24.0, 28.0]);
}

#[test]
fn shaken_camera() {
    let camera = Camera { zoom: 2.0, offset: (10.0, 20.0), angle: 0.0 }.shifted((3.0, -4.0));
    assert_eq!(camera, Camera { zoom: 2.0, offset: (13.0, 16.0), angle: 0.0 });
    assert_eq!(camera.to_screen(1.0, 1.0), (15.0, 18.0));
}

#[test]
fn tints() {
    // No tint leaves the frame as it is.
    assert_eq!(tint_fade(crate::host::types::NO_TINT), [0.0; 4]);
    let fade = tint_fade((255, 0, 128, 0));
    assert_eq!(fade[..2], [0.0, 1.0]);
    assert!((fade[2] - (1.0 - 0.2158)).abs() < 1e-3);
    assert_eq!(fade[3], 1.0);
}
