// A shared half-resolution atlas. Never sample across the split.
@group(0) @binding(0) var strip: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var<uniform> params: vec4f;

struct Vertex {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) field: u32,
}

@vertex fn vertex(@builtin(vertex_index) index: u32) -> Vertex {
    let i = index % 3u;
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Vertex(vec4f(uv * vec2f(2, -2) + vec2f(-1, 1), 0, 1), uv, index / 3u);
}

@fragment fn frost(in: Vertex) -> @location(0) vec4f {
    let field = in.field != 0u;
    let dims = vec2f(textureDimensions(strip));
    let origin = vec2f(0, select(0.0, params.x, field));
    let size = select(vec2f(dims.x, params.x), params.zw * 0.5, field);
    var at = origin + size * in.uv;
    var mask = smoothstep(0.0, params.y, 1.0 - in.uv.y);
    if field {
        let half_size = params.zw * 0.5;
        let radius = min(24.0, min(half_size.x, half_size.y));
        let local = (in.uv - 0.5) * params.zw;
        let corner = max(abs(local) - half_size + radius, vec2f(0));
        let edge = radius - length(corner);
        // Refract only the outer few points. Text and controls paint afterwards.
        at -= sign(local) * corner * (0.09 * (1.0 - smoothstep(0.0, 6.0, edge)));
        mask = smoothstep(0.0, 0.6, edge);
    }
    var color = vec4f(0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let weight = f32((2 - abs(x)) * (2 - abs(y))) / 16.0;
            // Rotate the field taps so dark text behind the editor does not
            // repeat in straight rows. Keep the same nine texture samples.
            let grid = vec2f(f32(x), f32(y));
            let rotated = grid * 2.15 + vec2f(-grid.y, grid.x) * 0.95;
            let tap = at + select(grid * 0.85, rotated, field);
            let uv = clamp(tap, origin + 0.5, origin + size - 0.5) / dims;
            color += weight * textureSample(strip, linear_sampler, uv);
        }
    }
    let luma = dot(color.rgb, vec3f(0.2126, 0.7152, 0.0722));
    let rgb = clamp(mix(vec3f(luma), color.rgb, 1.3), vec3f(0), vec3f(color.a));
    return vec4f(rgb, color.a) * mask;
}
