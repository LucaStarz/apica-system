// Built-in shader (compiled after `shader_prelude.wgsl`).

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_idx: u32,
    instance: InstanceInput,
) -> VertexOutput {
    return sprite_vertex(vertex_idx, instance);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return tinted(textureSample(t_diffuse, s_diffuse, in.uv), in);
}
