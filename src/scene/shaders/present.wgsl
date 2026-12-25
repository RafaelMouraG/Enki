// Last pass: softens the scene behind other pages, adds a trace of glow and
// grain, and encodes for the display.

@group(1) @binding(0) var scene: texture_2d<f32>;
@group(1) @binding(1) var blurred: texture_2d<f32>;

fn encode(c: vec3f) -> vec3f {
    let low = c * 12.92;
    let high = 1.055 * pow(max(c, vec3f(0.0)), vec3f(1.0 / 2.4)) - 0.055;
    return select(high, low, c <= vec3f(0.0031308));
}

// Leaves everything below 0.75 alone and rolls highlights off smoothly.
fn shoulder(c: vec3f) -> vec3f {
    let knee = 0.75;
    let over = max(c - knee, vec3f(0.0)) / (1.0 - knee);
    return min(c, vec3f(knee)) + (1.0 - knee) * over / (1.0 + over);
}

// What the finished scene looks like at `p`, before it's encoded. `frost` is how
// much of it is scattered on the way.
fn seen_through(p: vec2f, frost: f32) -> vec4f {
    let uv = p / f.view.xy;
    let calm = f.state.y;
    let soft = textureSampleLevel(blurred, clamped, uv, 0.0);
    let sharp = mix(textureSampleLevel(scene, clamped, uv, 0.0), soft, frost);
    var c = mix(sharp.rgb, soft.rgb, calm * 0.94);
    // Bright things glow a little, in the color of the water around them.
    let lit = max(max(f.shallow.r, f.shallow.g), f.shallow.b);
    let glow = 0.030 * (1.0 - f.state.w) * (1.0 - calm);
    c = mix(c, soft.rgb * mix(vec3f(0.6), f.shallow.rgb / lit, 0.8), glow);
    let alpha = max(mix(sharp.a, soft.a, calm * 0.94), calm * 0.55);
    // Other pages have text all over: keep the colors, lose the contrast.
    let quiet = mix(f.scrim.rgb, f.air_low.rgb, 0.5);
    c = mix(c, mix(quiet, c, mix(0.40, 0.46, f.state.w)), calm);
    return vec4f(c, alpha);
}

fn seen(p: vec2f) -> vec4f {
    return seen_through(p, 0.0);
}

@fragment
fn present(in: Screen) -> @location(0) vec4f {
    let there = seen(in.p);
    var c = encode(shoulder(there.rgb));
    let grain = hash21(in.clip.xy + fract(f.view.w) * 61.0) - 0.5;
    c += grain * mix(1.6, 1.2, f.state.w) / 255.0;
    return vec4f(c * there.a, there.a);
}
