// Built-in shader (compiled after `shader_prelude.wgsl`).

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_idx: u32,
    instance: InstanceInput,
) -> VertexOutput {
    let corner = quad_corner(vertex_idx);
    var out: VertexOutput;
    out.clip_position = logical_to_clip(instance.pos_size.xy + corner * instance.pos_size.zw);
    out.uv = instance.uv_rect.xy + corner * instance.uv_rect.zw;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return textureSample(t_diffuse, s_diffuse, in.uv);
}
