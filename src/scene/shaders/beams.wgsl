// Light shafts: the caustics smeared along the way the light travels. Two
// passes of eight samples reach as far as sixty-four would in one.

@group(1) @binding(0) var source: texture_2d<f32>;

fn smear(p: vec2f, stride: f32, raw: bool) -> vec4f {
    // The light comes from above the upper left, so the shafts fan out.
    let lamp = vec2f(f.view.x * 0.30, -f.view.y * 0.95);
    let up = normalize(lamp - p);
    var sum = 0.0;
    var total = 0.0;
    var weight = 1.0;
    for (var i = 0; i < 8; i++) {
        let q = p + up * stride * f32(i);
        var lit = textureSampleLevel(source, clamped, q / f.view.xy, 0.0).g;
        if (raw) {
            // Above the surface the light is still even.
            let edge = edge_at(q.x).back;
            lit = mix(1.0, min(lit, 4.0), smoothstep(edge, edge + 24.0, q.y));
        }
        sum += lit * weight;
        total += weight;
        weight *= 0.90;
    }
    return vec4f(vec3f(sum / total), 1.0);
}

@fragment
fn short_beams(in: Screen) -> @location(0) vec4f { return smear(in.p, 3.4, true); }

@fragment
fn long_beams(in: Screen) -> @location(0) vec4f { return smear(in.p, 27.0, false); }
