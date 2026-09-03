// ============================================================
// Screen
// ============================================================

struct Screen {
    size: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> screen: Screen;


// ============================================================
// Sprite texture
// ============================================================

@group(1) @binding(0)
var sprite_texture: texture_2d<f32>;

@group(1) @binding(1)
var sprite_sampler: sampler;


// ============================================================
// Vertex input
// ============================================================

struct VertexInput {
    // Quad vertex
    @location(0)
    position: vec2<f32>,

    @location(1)
    uv: vec2<f32>,

    // Sprite instance
    @location(2)
    instance_position: vec2<f32>,

    @location(3)
    instance_size: vec2<f32>,

    @location(4)
    uv_min: vec2<f32>,

    @location(5)
    uv_max: vec2<f32>,
};


// ============================================================
// Vertex output
// ============================================================

struct VertexOutput {
    @builtin(position)
    position: vec4<f32>,

    @location(0)
    uv: vec2<f32>,
};


// ============================================================
// Vertex shader
// ============================================================

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;

    // --------------------------------------------------------
    // Position en pixels
    // --------------------------------------------------------

    let pixel_position =
        input.instance_position +
        input.position * input.instance_size;


    // --------------------------------------------------------
    // Conversion pixels -> NDC
    //
    // WGPU :
    // X : -1 = gauche, +1 = droite
    // Y : -1 = bas,    +1 = haut
    //
    // Notre système :
    // X : 0 = gauche
    // Y : 0 = haut
    // --------------------------------------------------------

    let ndc = vec2<f32>(
        (pixel_position.x / screen.size.x) * 2.0 - 1.0,

        1.0 -
        (pixel_position.y / screen.size.y) * 2.0
    );


    // --------------------------------------------------------
    // Position finale
    // --------------------------------------------------------

    output.position = vec4<f32>(
        ndc,
        0.0,
        1.0
    );


    // --------------------------------------------------------
    // UV de la frame de la spritesheet
    // --------------------------------------------------------

    output.uv = mix(
        input.uv_min,
        input.uv_max,
        input.uv
    );

    return output;
}


// ============================================================
// Fragment shader
// ============================================================

@fragment
fn fs_main(
    input: VertexOutput
) -> @location(0) vec4<f32> {

    let color = textureSample(
        sprite_texture,
        sprite_sampler,
        input.uv
    );

    return color;
}
