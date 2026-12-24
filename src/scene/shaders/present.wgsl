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

// How much of the corner behind the names at the left is at `p`.
fn lull(p: vec2f) -> f32 {
    let fade = vec2f(max(f.lull.y - f.lull.x, 1.0), 110.0);
    let away = max((p - f.lull.xz) / fade, vec2f(0.0));
    return 1.0 - smoothstep(0.0, 1.0, length(away));
}

// Text can be read over it: light text over nothing too bright, dark text over
// nothing too dark. Most of the scene is already like that and stays as it is.
fn legible(c: vec3f, wet: f32) -> vec3f {
    let bright = luma(c);
    if (f.state.w > 0.5) {
        // As if more of the light around it reached there.
        let light = mix(f.air_low.rgb, f.shallow.rgb, wet);
        return mix(c, light, clamp((0.46 - bright) / max(luma(light) - bright, 0.01), 0.0, 1.0));
    }
    // Water in the shade is bluer than the lit water it was.
    let shade = mix(c / max(bright, 1e-4), f.mid.rgb / luma(f.mid.rgb), 0.6 * wet);
    let most = 0.075;
    return shade * most * (1.0 - exp(-bright / most));
}

@fragment
fn present(in: Screen) -> @location(0) vec4f {
    let uv = in.p / f.view.xy;
    let calm = f.state.y;
    let corner = lull(in.p);
    let still = max(calm, corner);
    let sharp = textureSampleLevel(scene, clamped, uv, 0.0);
    let soft = textureSampleLevel(blurred, clamped, uv, 0.0);
    // The lit line at the surface doesn't spread over the night behind the names.
    let wet = smoothstep(-10.0, 40.0, in.p.y - f.water.x);
    let night = (1.0 - calm) * (1.0 - wet) * (1.0 - f.state.w);
    let quieter = mix(soft.rgb, min(soft.rgb, sharp.rgb), night);
    var c = mix(sharp.rgb, quieter, still * 0.94);
    // Bright things glow a little, in the color of the water around them.
    let lit = max(max(f.shallow.r, f.shallow.g), f.shallow.b);
    let glow = 0.030 * (1.0 - f.state.w) * (1.0 - still);
    c = mix(c, soft.rgb * mix(vec3f(0.6), f.shallow.rgb / lit, 0.8), glow);
    let alpha = max(mix(sharp.a, soft.a, still * 0.94), still * 0.55);
    // Other pages have text all over: keep the colors, lose the contrast.
    let quiet = mix(f.scrim.rgb, f.air_low.rgb, 0.5);
    c = mix(c, mix(quiet, c, mix(0.40, 0.46, f.state.w)), calm);
    c = mix(c, legible(c, wet), corner);
    c = encode(shoulder(c));
    let grain = hash21(in.clip.xy + fract(f.view.w) * 61.0) - 0.5;
    c += grain * mix(1.6, 1.2, f.state.w) / 255.0;
    return vec4f(c * alpha, alpha);
}
