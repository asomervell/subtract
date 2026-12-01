struct Rectangle {
    origin: vec2<f32>,
    size: vec2<f32>,
}

struct Vertex {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@group(0) @binding(0) var pixels: texture_2d<f32>;
@group(0) @binding(1) var pixel_sampler: sampler;
@group(0) @binding(2) var<uniform> rectangle: Rectangle;
@group(1) @binding(0) var<uniform> logical_size: vec2<f32>;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2(f32(index % 2u), f32(index / 2u));
    let point = rectangle.origin + uv * rectangle.size;
    let clip = (point / logical_size) * vec2(2.0, -2.0) + vec2(-1.0, 1.0);
    return Vertex(vec4(clip, 0.0, 1.0), uv);
}

@fragment
fn fragment(input: Vertex) -> @location(0) vec4<f32> {
    return textureSample(pixels, pixel_sampler, input.uv);
}
