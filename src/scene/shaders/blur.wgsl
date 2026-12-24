// Dual Kawase blur: halve the image a few times, then double it back, sampling
// between texels on the way. Wide blurs for the price of a few small passes.

@group(1) @binding(0) var source: texture_2d<f32>;

fn tap(uv: vec2f) -> vec4f {
    return textureSampleLevel(source, clamped, uv, 0.0);
}

@fragment
fn shrink(in: Screen) -> @location(0) vec4f {
    let uv = in.p / f.view.xy;
    let h = 0.5 / vec2f(textureDimensions(source));
    var sum = tap(uv) * 4.0;
    sum += tap(uv - h) + tap(uv + h);
    sum += tap(uv + vec2f(h.x, -h.y)) + tap(uv + vec2f(-h.x, h.y));
    return sum / 8.0;
}

@fragment
fn grow(in: Screen) -> @location(0) vec4f {
    let uv = in.p / f.view.xy;
    let h = 0.5 / vec2f(textureDimensions(source));
    var sum = tap(uv + vec2f(-h.x * 2.0, 0.0)) + tap(uv + vec2f(h.x * 2.0, 0.0));
    sum += tap(uv + vec2f(0.0, h.y * 2.0)) + tap(uv + vec2f(0.0, -h.y * 2.0));
    sum += (tap(uv + h) + tap(uv - h) + tap(uv + vec2f(h.x, -h.y)) + tap(uv + vec2f(-h.x, h.y))) * 2.0;
    return sum / 12.0;
}
