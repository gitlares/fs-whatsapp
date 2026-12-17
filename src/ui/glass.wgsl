// One logical point per texel. The sharp transcript is already underneath.
@group(0) @binding(0) var strip: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var<uniform> fade: f32;

struct Vertex {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
}

@vertex fn vertex(@builtin(vertex_index) i: u32) -> Vertex {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Vertex(vec4f(uv * vec2f(2, -2) + vec2f(-1, 1), 0, 1), uv);
}

@fragment fn frost(in: Vertex) -> @location(0) vec4f {
    let step = 1.45 / vec2f(textureDimensions(strip));
    var color = vec4f(0);
    // A 3x3 tent with bilinear filtering, confined to the header.
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let weight = f32((2 - abs(x)) * (2 - abs(y))) / 16.0;
            color += weight * textureSample(strip, linear_sampler, in.uv + step * vec2f(f32(x), f32(y)));
        }
    }
    let luma = dot(color.rgb, vec3f(0.2126, 0.7152, 0.0722));
    let rgb = clamp(mix(vec3f(luma), color.rgb, 1.3), vec3f(0), vec3f(color.a));
    return vec4f(rgb, color.a) * smoothstep(0.0, fade, 1.0 - in.uv.y);
}
