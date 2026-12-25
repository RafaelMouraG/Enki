// Light shafts: the caustics smeared along the way the light travels. Two
// passes of eight samples reach as far as sixty-four would in one.

@group(1) @binding(0) var source: texture_2d<f32>;
@group(1) @binding(1) var result: texture_storage_2d<rgba16float, write>;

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

fn center_of(id: vec2u) -> vec2f {
    return (vec2f(id) + 0.5) / vec2f(textureDimensions(result)) * f.view.xy;
}

@compute @workgroup_size(8, 8)
fn short_beams(@builtin(global_invocation_id) id: vec3u) {
    textureStore(result, id.xy, smear(center_of(id.xy), 3.4, true));
}

@compute @workgroup_size(8, 8)
fn long_beams(@builtin(global_invocation_id) id: vec3u) {
    textureStore(result, id.xy, smear(center_of(id.xy), 27.0, false));
}
