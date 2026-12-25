// Dual Kawase blur: halve the image a few times, then double it back, sampling
// between texels on the way. Wide blurs for the price of a few small passes.

@group(1) @binding(0) var source: texture_2d<f32>;
@group(1) @binding(1) var result: texture_storage_2d<rgba16float, write>;

fn tap(uv: vec2f) -> vec4f {
    return textureSampleLevel(source, clamped, uv, 0.0);
}

fn halved(uv: vec2f) -> vec4f {
    let h = 0.5 / vec2f(textureDimensions(source));
    var sum = tap(uv) * 4.0;
    sum += tap(uv - h) + tap(uv + h);
    sum += tap(uv + vec2f(h.x, -h.y)) + tap(uv + vec2f(-h.x, h.y));
    return sum / 8.0;
}

fn doubled(uv: vec2f) -> vec4f {
    let h = 0.5 / vec2f(textureDimensions(source));
    var sum = tap(uv + vec2f(-h.x * 2.0, 0.0)) + tap(uv + vec2f(h.x * 2.0, 0.0));
    sum += tap(uv + vec2f(0.0, h.y * 2.0)) + tap(uv + vec2f(0.0, -h.y * 2.0));
    sum += (tap(uv + h) + tap(uv - h) + tap(uv + vec2f(h.x, -h.y)) + tap(uv + vec2f(-h.x, h.y))) * 2.0;
    return sum / 12.0;
}

fn center_of(id: vec2u) -> vec2f {
    return (vec2f(id) + 0.5) / vec2f(textureDimensions(result));
}

@compute @workgroup_size(8, 8)
fn shrink(@builtin(global_invocation_id) id: vec3u) {
    textureStore(result, id.xy, halved(center_of(id.xy)));
}

@compute @workgroup_size(8, 8)
fn grow(@builtin(global_invocation_id) id: vec3u) {
    textureStore(result, id.xy, doubled(center_of(id.xy)));
}

// The same halving for a background's mip levels, whose format can't be stored to.
@fragment
fn mip(in: Screen) -> @location(0) vec4f {
    return halved(in.p / f.view.xy);
}
