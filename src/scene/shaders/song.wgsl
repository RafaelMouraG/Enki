// The song in the player's glass: a liquid the color of its cover that fills it from
// the left as the song goes on, and a record that looks out from behind the cover.
// Comes with glass.wgsl.

// Bright threads that wander through it, drawn out along the way it flows.
fn threads(at: vec2f) -> f32 {
    let q = vec2f(at.x * 0.0085 - f.song_flow.x, at.y * 0.036);
    let bent = vec2f(noise(q * 2.0 + 7.0), noise(q * 2.0 + 31.0)) * vec2f(0.7, 1.3);
    let n = noise(q * 2.0 + bent + 60.0);
    return pow(1.0 - abs(n * 2.0 - 1.0), 6.0);
}

// The part of the record that shows is a rim of grooves with the light on them.
fn record(at: vec2f, it: Pane, under: vec3f) -> vec3f {
    let radius = it.song.z;
    let q = at - vec2f(it.song.y, it.rect.w * 0.5);
    let away = length(q);
    let c = under * (1.0 - 0.45 * exp(-max(away - radius, 0.0) / 4.0));
    let there = clamp(0.5 - (away - radius) * f.view.z, 0.0, 1.0);
    if (there <= 0.0) {
        return c;
    }
    let angle = atan2(q.y, q.x);
    let groove = 0.5 + 0.5 * sin(away * TAU / 1.8);
    // The lamp's light stays where it is. What's uneven about the record turns.
    let lamp = pow(abs(cos(angle + 0.62)), 16.0);
    let turning = pow(abs(cos(angle - f.song_flow.w)), 26.0);
    let light = mix(vec3f(1.0), f.song_lit.rgb, 0.5);
    var disc = vec3f(0.010 + 0.008 * groove);
    disc += light * (lamp * 0.16 + turning * 0.20) * (0.35 + 0.65 * groove);
    disc += light * 0.10 * exp(-sq((radius - away - 0.8) / 0.7));
    return mix(c, disc, there);
}

// What the pane shows at `p`, `empty` being without the song. `at` is measured from
// its corner.
fn poured(p: vec2f, it: Pane, empty: vec3f) -> vec3f {
    let at = p - it.rect.xy;
    let wide = it.rect.z;
    let tall = it.rect.w;
    let light = f.state.w;
    let flows = f.song.y;
    // A glass that's no wider than its cover is just full.
    let known = f.song.z * smoothstep(4.0, 30.0, wide - it.song.x);

    // Its front: waves run along it and it climbs the glass above and below.
    let v = at.y / tall;
    let climbs = 4.0 * exp(-max(min(at.y, tall - at.y), 0.0) / 3.5);
    let waves = 1.5 * sin(v * 5.5 + f.song_flow.y) + 0.8 * sin(v * 10.5 - f.song_flow.z);
    let far = mix(it.song.x, wide, f.song.x) + climbs + waves * f.song.w;
    let back = mix(wide + 20.0, far, known) - at.x;
    let wet = clamp(0.5 + back * f.view.z, 0.0, 1.0);

    // Light comes in at the front, and some from above.
    let inside = max(back, 0.0);
    let above = exp(-max(at.y, 0.0) / (tall * 0.30));
    let below = smoothstep(0.35, 1.0, v);
    var body = mix(f.song_mid.rgb, f.song_shallow.rgb, exp(-inside / 42.0));
    body = mix(f.song_deep.rgb, body, exp(-inside / 260.0));
    let lines = threads(at);
    let behind = luma(empty);
    var c: vec3f;
    if (light > 0.5) {
        // Dark text goes on it: a tint, not a color.
        let tint = mix(body, f.song_veins.rgb, lines * 0.6 + above * 0.2);
        c = mix(empty, tint * mix(1.0, behind, 0.2), wet * mix(0.70, 0.92, flows));
    } else {
        let moving = mix(0.50, 1.0, flows);
        var liquid = body * (0.86 + 0.30 * above - 0.26 * below);
        liquid += f.song_veins.rgb * lines * (0.05 + 0.13 * exp(-inside / 110.0));
        // What's behind it shows in its color.
        liquid += f.song_shallow.rgb * behind * 1.5;
        c = mix(empty, liquid * moving, wet * 0.96);
        // Some of its light gets ahead of it.
        c += f.song_shallow.rgb * exp(-max(-back, 0.0) / 12.0) * (1.0 - wet) * 0.22 * known * moving;
    }
    let line = exp(-sq((back - 0.8) / 0.75)) * known * mix(0.6, 1.0, flows);
    c = mix(c, f.song_lit.rgb, line * mix(0.9, 0.75, light));
    if (it.song.z > 0.0) {
        c = record(at, it, c);
    }
    // The cover's shadow.
    let inset = it.song.x - it.song.w;
    let half = tall * 0.5 - inset;
    let corner = max(it.form.x - inset, 0.0);
    let d = box(at - vec2f(it.song.w - half, tall * 0.5 + 1.0), vec2f(half), corner);
    return c * (1.0 - mix(0.5, 0.22, light) * exp(-max(d, 0.0) / 4.0));
}
