@group(0) @binding(0) var<uniform> logical_size: vec2<f32>;

struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
}

@vertex
fn vertex(
    @builtin(vertex_index) index: u32,
    @location(0) rect: vec4<u32>,
    @location(1) rgb: u32,
) -> Vertex {
    let corner = vec2(f32(index & 1u), f32(index >> 1u));
    let point = vec2<f32>(rect.xy) + corner * vec2<f32>(rect.zw);
    let clip = point / logical_size * vec2(2.0, -2.0) + vec2(-1.0, 1.0);
    let srgb = vec3<f32>(vec3((rgb >> 16u) & 255u, (rgb >> 8u) & 255u, rgb & 255u)) / 255.0;
    let linear = select(pow((srgb + 0.055) / 1.055, vec3(2.4)), srgb / 12.92, srgb <= vec3(0.04045));
    return Vertex(vec4(clip, 0.0, 1.0), linear);
}

@fragment
fn fragment(input: Vertex) -> @location(0) vec4<f32> {
    return vec4(input.color, 1.0);
}
