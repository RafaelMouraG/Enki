// The tank: wall, digits, water in front of them, and the surface in between.

@group(1) @binding(0) var caustics: texture_2d<f32>;
@group(1) @binding(1) var beams: texture_2d<f32>;

const CELL = vec4f(-0.16, -0.18, 0.94, 1.10);
const CAP = 0.73;

// Four taps between texels: the brightest folds are thinner than one.
fn caustic(p: vec2f) -> vec3f {
    let uv = p / f.view.xy;
    let h = 0.75 / vec2f(textureDimensions(caustics));
    return 0.25 * (textureSampleLevel(caustics, clamped, uv + h, 0.0).rgb
        + textureSampleLevel(caustics, clamped, uv - h, 0.0).rgb
        + textureSampleLevel(caustics, clamped, uv + vec2f(h.x, -h.y), 0.0).rgb
        + textureSampleLevel(caustics, clamped, uv + vec2f(-h.x, h.y), 0.0).rgb);
}

// ---- The wall ---------------------------------------------------------------

// The wall without a picture: light falls on it from the upper left.
fn plaster(p: vec2f) -> vec3f {
    let t = clamp(p.y / f.view.y, 0.0, 1.0);
    let c = mix(f.air_top.rgb, f.air_low.rgb, smoothstep(0.0, 1.0, t));
    let lamp = length((p - vec2f(f.view.x * 0.34, -f.view.y * 0.12)) / vec2f(f.view.x * 0.75, f.view.y * 0.95));
    return c * (1.0 + 0.55 * exp(-lamp * lamp * 2.2) * (1.0 - 0.8 * f.state.w));
}

fn wall(p: vec2f, blur: f32) -> vec3f {
    if (f.backdrop_info.x > 1.5) {
        return f.scrim.rgb;
    }
    let at = p / f.view.xy;
    let lod = blur + f.backdrop_info.z;
    var c: vec3f;
    if (f.backdrop_info.x > 0.5) {
        // Comes into focus as it appears.
        let soft = lod + 4.0 * sq(1.0 - f.fade.x);
        let image = textureSampleLevel(backdrop, clamped, at * f.backdrop.xy + f.backdrop.zw, soft).rgb;
        c = mix(image, f.scrim.rgb, f.backdrop_info.y);
    } else {
        c = plaster(p);
    }
    if (f.fade.x < 0.999) {
        var before: vec3f;
        if (f.fade.y > 0.5) {
            // Dissolves on its way out.
            let soft = lod + 6.0 * smoothstep(0.0, 0.4, f.fade.x);
            let image = textureSampleLevel(backdrop_before, clamped, at * f.backdrop_was.xy + f.backdrop_was.zw, soft).rgb;
            before = mix(image, f.scrim.rgb, f.backdrop_info.y);
        } else {
            before = plaster(p);
        }
        c = mix(before, c, f.fade.x);
    }
    return c;
}

// 1 with a picture on the wall, 0 without, in between while they change.
fn pictured() -> f32 {
    let now = step(0.5, f.backdrop_info.x) * step(f.backdrop_info.x, 1.5);
    return mix(f.fade.y, now, f.fade.x);
}

// ---- The digits -------------------------------------------------------------

fn glyph(uv: vec2f, index: f32) -> f32 {
    let layer = i32(index + 0.5);
    let light = textureSampleLevel(glyphs, clamped, uv, layer, 0.0).r;
    let medium = textureSampleLevel(glyphs, clamped, uv, layer + 11, 0.0).r;
    return mix(light, medium, f.backdrop_info.w);
}

fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * k * 0.25;
}

// Distance to the nearest digit's edge in logical pixels, negative inside.
fn digits(p: vec2f) -> f32 {
    let em = f.digits.z;
    if (f.digits.w < 0.004 || em < 1.0) {
        return 1e4;
    }
    let local = vec2f(p.x - f.digits.x, f.digits.y + CAP * 0.5 * em - p.y) / em;
    if (local.y < -0.4 || local.y > 1.2 || abs(local.x) > 2.4) {
        return 1e4;
    }
    var nearest = 10.0;
    for (var i = 0; i < 8; i++) {
        let slot = f.slots[i];
        let extra = f.slot_extra[i];
        if (extra.x < 0.004) {
            continue;
        }
        let at = vec2f(local.x - slot.w, local.y - extra.y) - CELL.xy;
        if (at.x < 0.0 || at.x > CELL.z || at.y < 0.0 || at.y > CELL.w) {
            continue;
        }
        let uv = vec2f(at.x / CELL.z, 1.0 - at.y / CELL.w);
        var d = glyph(uv, slot.y);
        if (slot.z < 1.0) {
            // The ink runs: new strokes grow out of the old ones, which drain
            // away, and it never leaves the strokes of the two digits.
            let t = slot.z * slot.z * (3.0 - 2.0 * slot.z);
            let loose = sin(PI * t);
            let before = glyph(uv, slot.x);
            let reached = mix(before, d, t) - 0.062 * loose;
            let strokes = smooth_min(before, d, 0.002 + 0.06 * loose);
            d = -smooth_min(-reached, -strokes, 0.002 + 0.07 * loose);
        }
        d += (1.0 - extra.x) * 0.075;
        nearest = min(nearest, d);
    }
    return nearest * em;
}

// Darkness of the digits' shadow; offset and softness are in ems.
fn shadow_at(p: vec2f, offset: vec2f, soft: vec2f) -> f32 {
    let em = f.digits.z;
    return f.digits.w * (1.0 - smoothstep(soft.x * em, soft.y * em, digits(p - offset * em)));
}

fn coverage(distance: f32) -> f32 {
    return clamp(0.5 - distance * f.view.z, 0.0, 1.0);
}

// Porcelain: soft light from above, a darker lower lip.
fn digit_color(p: vec2f, distance: f32) -> vec3f {
    let em = f.digits.z;
    let height = clamp((f.digits.y + CAP * 0.5 * em - p.y) / (CAP * em), 0.0, 1.0);
    let e = 1.2;
    let slope = vec2f(
        digits(p + vec2f(e, 0.0)) - digits(p - vec2f(e, 0.0)),
        digits(p + vec2f(0.0, e)) - digits(p - vec2f(0.0, e)),
    ) / (2.0 * e);
    let lip = smoothstep(-0.055 * em, 0.0, distance);
    let shade = dot(slope, normalize(vec2f(-0.35, -1.0))) * lip;
    let base = f.ink.rgb * mix(0.86, 1.0, height);
    if (f.state.w > 0.5) {
        return base + shade * 0.05;
    }
    return base * (1.0 + shade * 0.16);
}

fn dry(p: vec2f) -> vec3f {
    var c = wall(p, 0.0);
    // Light thrown up from the water.
    let edge = edge_at(p.x);
    let above = max(edge.back - p.y, 0.0);
    let reach = exp(-above / 120.0) * f.water.w;
    let patches = smoothstep(0.25, 0.8, noise(vec2f(p.x / 210.0 + f.drift.y, p.y / 260.0)));
    let dance = caustic(p).g * patches * smoothstep(0.0, 40.0, above);
    if (f.state.w > 0.5) {
        // A pale wall can't get much brighter, so it takes on the water's tint
        // and the reflections are what stays white.
        let tint = f.shallow.rgb / max(max(f.shallow.r, f.shallow.g), f.shallow.b);
        c *= mix(vec3f(1.0), tint, 0.55 * reach) * (1.0 - 0.07 * reach);
        c += f.glow.rgb * dance * reach * 0.13;
    } else {
        c += f.glow.rgb * f.mid.rgb * (dance * 0.42 + 0.16) * reach * 0.75;
    }
    if (f.misc.y > 0.004) {
        c = with_rain(p, c, rain(p, 0.0) * 0.45 + rain(p, 1.0) * 0.7);
    }
    return c;
}

// ---- Rain (a break fills the tank) ----------------------------------------------

// Streaks in columns, each column at its own pace. Higher layers are nearer.
fn rain(p: vec2f, layer: f32) -> f32 {
    let width = 10.0 + 9.0 * layer;
    let x = (p.x + p.y * 0.04) / width + layer * 53.0;
    let seed = hash22(vec2f(floor(x), layer * 17.0 + 3.0));
    let speed = (620.0 + 240.0 * layer) * (0.85 + 0.3 * seed.y);
    let period = 700.0 + 900.0 * seed.x;
    let behind = f.misc.z * speed + seed.x * 7919.0 - p.y;
    let along = behind - period * floor(behind / period);
    let tail = 24.0 + 26.0 * layer;
    let streak = smoothstep(0.0, 2.5, along) * (1.0 - smoothstep(0.0, tail, along));
    let across = abs(fract(x) - 0.5) * width;
    let half = 0.42 + 0.26 * layer;
    return streak * clamp((half - across) * f.view.z + 0.5, 0.0, 1.0) * f.misc.y;
}

fn with_rain(p: vec2f, c: vec3f, amount: f32) -> vec3f {
    let bright = mix(f.shallow.rgb, f.glow.rgb, 0.45);
    let dark = mix(f.mid.rgb, f.deep.rgb, 0.5);
    return mix(c, mix(bright, dark, f.state.w), amount * mix(0.62, 0.5, f.state.w));
}

fn with_digits(p: vec2f, behind: vec3f) -> vec3f {
    let d = digits(p);
    var c = behind;
    // Contact shadow on the wall.
    c *= 1.0 - 0.42 * shadow_at(p, vec2f(0.014, 0.042), vec2f(-0.037, 0.14)) * mix(1.0, 0.35, f.state.w);
    if (d < 2.0) {
        c = mix(c, digit_color(p, d), coverage(d) * f.digits.w);
    }
    return c;
}

// ---- Under water ------------------------------------------------------------

fn water_tone(depth: f32) -> vec3f {
    // Light dies off exponentially; the hue follows it down.
    let upper = mix(f.mid.rgb, f.shallow.rgb, exp(-depth / 95.0));
    return mix(f.deep.rgb, upper, exp(-sq(depth / 520.0)));
}

// Slow bending of whatever is seen through the water.
fn wobble(p: vec2f, depth: f32) -> vec2f {
    let a = f.phases[0];
    let b = f.phases[1];
    let n = vec2f(
        sin(p.y / 47.0 + p.x / 190.0 - a.x * 2.0) + 0.6 * sin(p.y / 29.0 - p.x / 83.0 + a.z),
        sin(p.x / 71.0 + p.y / 130.0 + a.y) + 0.5 * sin(p.x / 41.0 - b.x),
    );
    // Strongest just under the surface, where the waves are.
    return n * vec2f(1.7, 1.2) * (0.55 + 1.3 * exp(-depth / 70.0));
}

// ---- Ice (the timer is paused) ------------------------------------------------

struct Ice {
    amount: f32,
    shift: vec2f, // blocks of ice bend the light their own way
    crack: f32,   // white fractures
    trapped: f32, // air bubbles caught while freezing
};

// Cells with their borders: x is the distance to the border, yz the cell.
fn cells(p: vec2f) -> vec3f {
    let base = floor(p);
    let t = p - base;
    var nearest = 8.0;
    var to_nearest = vec2f(0.0);
    var cell = vec2f(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let g = vec2f(f32(x), f32(y));
            let r = g + hash22(base + g) - t;
            let d = dot(r, r);
            if (d < nearest) {
                nearest = d;
                to_nearest = r;
                cell = base + g;
            }
        }
    }
    var border = 8.0;
    for (var y = -2; y <= 2; y++) {
        for (var x = -2; x <= 2; x++) {
            let g = vec2f(f32(x), f32(y)) + cell - base;
            let r = g + hash22(base + g) - t;
            let apart = r - to_nearest;
            if (dot(apart, apart) > 1e-4) {
                border = min(border, dot(0.5 * (to_nearest + r), normalize(apart)));
            }
        }
    }
    return vec3f(border, cell);
}

// Air that was rising when the water froze: flat white discs, piled up in
// columns, as in a frozen lake.
fn trapped_air(p: vec2f, layer: f32) -> f32 {
    let size = vec2f(96.0, 13.0) * (1.0 + 0.7 * layer);
    let q = p / size + vec2f(layer * 37.0, layer * 11.0);
    let column = floor(q.x);
    let pile = hash22(vec2f(column, 5.0 + layer * 3.0));
    // Piles start and end at different depths, and most columns have none.
    let present = smoothstep(0.62, 0.70, noise(vec2f(column * 3.7 + 1.3, q.y * 0.09)));
    if (present < 0.01) {
        return 0.0;
    }
    let row = floor(q.y);
    let r = hash22(vec2f(column * 7.0 + 2.0, row));
    let there = step(0.34, hash21(vec2f(row + 0.5, column * 3.0 + 1.0)));
    let big = r.x * r.x;
    let half = vec2f(mix(2.2, 11.0, big), mix(1.3, 3.4, big) * (0.8 + 0.4 * r.y)) * (0.7 + 0.6 * pile.y);
    let center = vec2f(0.5 + (pile.x - 0.5) * 0.5 + (r.y - 0.5) * 0.10, 0.5 + (r.y - 0.5) * 0.36);
    let d = length((fract(q) - center) * size / half);
    let disc = 1.0 - smoothstep(0.75, 1.05, d);
    return disc * mix(0.40, 1.0, smoothstep(0.0, 0.95, d)) * present * there * (1.0 - 0.4 * layer);
}

fn ice_at(p: vec2f, depth: f32) -> Ice {
    let frost = f.state.x;
    if (frost < 0.004) {
        return Ice(0.0, vec2f(0.0), 0.0, 0.0);
    }
    // Grows down from the surface and in from the sides, unevenly.
    let side = min(p.x, f.view.x - p.x);
    let reach = depth / max(f.view.y - f.water.x, 60.0) * 0.55 - exp(-side / 150.0) * 0.25;
    let grown = smoothstep(0.0, 0.34, frost * 1.32 - reach - noise(p / 46.0) * 0.30);
    let bent = p + (vec2f(fbm(p / 110.0), fbm(p / 110.0 + 31.0)) - 0.5) * 90.0;
    let big = cells(bent / vec2f(330.0, 215.0) + 7.0);
    let small = cells(bent / vec2f(118.0, 84.0) + 90.0);
    // Fractures run out before they meet; the wide ones show their flat side.
    let runs = smoothstep(0.34, 0.60, noise(p / 170.0 + 3.0));
    let hair = smoothstep(0.52, 0.78, noise(p / 120.0 + 9.0));
    let side_lit = step(0.5, hash21(big.yz + 11.0));
    let plane = exp(-big.x * 13.0) * side_lit * (0.35 + 0.65 * noise(bent / vec2f(9.0, 60.0)));
    let line = (exp(-big.x * 210.0) + plane * 0.30) * runs + exp(-small.x * 120.0) * 0.35 * hair;
    let wide = hash22(big.yz + 3.0) - 0.5;
    let turn = hash22(small.yz) - 0.5;
    let air = trapped_air(p, 0.0) + trapped_air(p, 1.0);
    return Ice(grown, (wide * 26.0 + turn * 7.0) * grown, line * grown, air * grown);
}

fn freeze(c: vec3f, ice: Ice, depth: f32) -> vec3f {
    if (ice.amount < 0.004) {
        return c;
    }
    let pale = mix(f.shallow.rgb, f.glow.rgb, 0.35);
    // Clear and cold below, milky where it froze first.
    var frozen = mix(vec3f(luma(c)), c, 0.72) * vec3f(0.95, 1.0, 1.05) * 1.04;
    frozen = mix(frozen, pale, 0.10 + 0.42 * exp(-depth / 58.0));
    let lit = 0.30 + 0.70 * exp(-depth / 300.0);
    frozen = mix(frozen, pale, clamp(ice.trapped * mix(0.34, 0.5, f.state.w) * lit, 0.0, 1.0));
    frozen = mix(frozen, f.glow.rgb, clamp(ice.crack * mix(0.42, 0.65, f.state.w) * lit, 0.0, 1.0));
    return mix(c, frozen, ice.amount);
}

fn wet(p: vec2f) -> vec3f {
    let edge = edge_at(p.x);
    let depth = max(p.y - edge.front, 0.0);
    let bend = wobble(p, depth);
    // Things behind the glass and the water look closer than they are.
    let center = f.view.x * 0.5;
    let straight = vec2f(center + (p.x - center) * 0.955, edge.front + depth * 0.955);
    let ice = ice_at(p, depth);
    let seen = straight + bend + ice.shift;

    let light = mix(caustic(straight + ice.shift * 1.6), vec3f(1.0), ice.amount * 0.45);
    let fade = exp(-depth / 430.0) * smoothstep(0.0, 26.0, depth);
    let tone = water_tone(depth);
    let shafts = textureSampleLevel(beams, clamped, p / f.view.xy, 0.0).r;

    // The wall, dimmed and tinted by the water in front of it.
    var c = tone * (0.84 + 0.62 * (shafts - 1.0) * exp(-depth / 640.0) * smoothstep(0.0, 60.0, depth));
    let picture = pictured();
    if (picture > 0.004) {
        let through = exp(-(1.0 - f.shallow.rgb) * (0.7 + depth / 260.0));
        c = mix(c, c * 0.62 + wall(seen, 0.6) * through * 1.25, picture);
    }
    let gain = mix(0.52, 0.20, f.state.w);
    c += f.glow.rgb * tone * (light - 1.0) * fade * gain;
    c = freeze(c, ice, depth);
    c += f.glow.rgb * f.shallow.rgb * max(shafts - 1.08, 0.0) * exp(-depth / 380.0) * 0.20 * (1.0 - 0.6 * f.state.w);
    // Little light gets to the floor, so what lies there stands out.
    let bed = smoothstep(104.0, 24.0, f.view.y - p.y) * f.misc.w * (1.0 - f.state.w);
    c *= 1.0 - 0.56 * bed;

    // The submerged part of the digits: magnified, so it breaks at the
    // waterline like a straw in a glass.
    if (f.digits.w > 0.004) {
        let mid = (edge.front + edge.back) * 0.5;
        let at = vec2f(f.digits.x + (p.x - f.digits.x) / 1.045, mid + (p.y - mid) / 1.03) + (bend * 0.7 + ice.shift * 0.10) * min(f.digits.z / 160.0, 1.0);
        c *= 1.0 - 0.40 * shadow_at(at, vec2f(0.018, 0.055), vec2f(-0.046, 0.175)) * mix(1.0, 0.4, f.state.w);
        let d = digits(at);
        if (d < 2.0) {
            let absorbed = exp(-(1.0 - f.shallow.rgb) * (0.10 + depth / 640.0));
            var ink = digit_color(at, d) / max(f.ink.rgb, vec3f(1e-3)) * f.ink_wet.rgb;
            let dance = mix(caustic(at * vec2f(1.0, 0.92) + vec2f(31.0, edge.back * 0.08)), vec3f(1.0), ice.amount);
            ink = ink * absorbed * (0.80 + 0.26 * dance * fade) + tone * 0.06;
            ink = mix(ink, ink * 0.8 + 0.2 * f.glow.rgb, ice.amount * 0.6 * (1.0 - f.state.w)) + ice.crack * 0.06;
            c = mix(c, ink, coverage(d) * f.digits.w);
        }
    }
    return max(c, vec3f(0.0));
}

// ---- Surface ----------------------------------------------------------------

@fragment
fn tank(in: Screen) -> @location(0) vec4f {
    let p = in.p;
    let edge = edge_at(p.x);
    let mid = (edge.front + edge.back) * 0.5;
    let top_seen = edge.back < edge.front; // looking down on the surface
    let upper = min(edge.front, edge.back);
    let lower = max(edge.front, edge.back);
    var c: vec3f;

    if (p.y < upper) {
        c = with_digits(p, dry(p));
        if (f.misc.y > 0.004) {
            c = with_rain(p, c, rain(p, 2.0));
        }
    } else if (p.y >= lower) {
        c = wet(p);
    } else {
        let t = (p.y - upper) / max(lower - upper, 1e-3);
        // Glints are squashed by the grazing angle.
        let g = noise(vec2f(p.x / 58.0 + f.drift.z * 1.4, t * 2.6 + f.drift.y))
              + 0.5 * noise(vec2f(p.x / 21.0 - f.drift.w, t * 4.0 - f.drift.z));
        let rough = g - 0.75;
        if (top_seen) {
            // The surface from above mirrors the room.
            let mirror = vec2f(p.x + rough * 16.0, edge.back - (p.y - edge.back) * 2.4 + rough * 14.0);
            let reflected = with_digits(mirror, wall(mirror, 2.5));
            let body = mix(f.shallow.rgb, f.mid.rgb, 0.35 + 0.35 * t);
            c = mix(body * 0.86, reflected * 1.1, mix(0.55, 0.22, t));
            c += f.glow.rgb * smoothstep(0.42, 0.95, g) * 0.16 * (1.0 - f.state.w * 0.5);
        } else {
            // From below it is a mirror of the water itself.
            let mirror = vec2f(p.x + rough * 20.0, lower + (lower - p.y) * 2.2 + rough * 12.0);
            c = wet(mirror) * 0.92 + f.glow.rgb * smoothstep(0.45, 1.0, g) * 0.14;
        }
        // The digits stand in the middle of the tank, so they cut the surface.
        let front_half = select(p.y > mid, p.y < mid, top_seen);
        if (front_half && f.digits.w > 0.004) {
            let d = digits(p);
            if (d < 2.0) {
                c = mix(c, digit_color(p, d), coverage(d) * f.digits.w);
            }
        }
    }

    // Frost settles on the frozen surface.
    if (f.state.x > 0.004 && p.y > upper - 14.0) {
        let grain = fbm(vec2f(p.x / 9.0, p.y / 13.0));
        let crust = smoothstep(9.0 * grain + 3.0, -2.0, p.y - lower) * smoothstep(-6.0 * grain - 1.0, 2.0, p.y - upper);
        let snow = mix(vec3f(luma(f.shallow.rgb)), vec3f(1.0), 0.72) * (0.62 + 0.45 * grain);
        c = mix(c, snow, crust * f.state.x * 0.92);
    }
    // Water climbs the glass: a bright bead with a dark line under it.
    let steep = sqrt(1.0 + edge.slope * edge.slope);
    let front = (p.y - edge.front) / steep;
    let back = (p.y - edge.back) / steep;
    let bead = (exp(-sq((front + 0.2) * 1.05)) * 0.85 + exp(-sq((front - 2.4) * 0.42)) * 0.20) * (1.0 - 0.75 * f.state.x);
    let under = exp(-sq((front - 5.5) * 0.28)) * 0.16;
    c = c * (1.0 - under) + f.glow.rgb * mix(f.shallow.rgb, vec3f(1.0), 0.55) * bead * mix(0.95, 1.0, f.state.w);
    c += f.glow.rgb * f.shallow.rgb * exp(-sq(back * 0.9)) * 0.38;
    // Light gathers just below the surface.
    if (front > 0.0) {
        c += f.glow.rgb * f.shallow.rgb * exp(-front / 15.0) * 0.17 * (1.0 - 0.6 * f.state.w);
    }
    c += f.glow.rgb * f.shallow.rgb * f.state.z * 0.35 * exp(-abs(front) / 160.0);
    c = with_float(p, c);
    return vec4f(c, opacity(p, c, upper));
}

// How much of what's under the scene it hides. Only a see-through wall lets
// anything by: a little through the water, almost everything above it.
fn opacity(p: vec2f, c: vec3f, upper: f32) -> f32 {
    if (f.backdrop_info.x < 1.5) {
        return 1.0;
    }
    let water = smoothstep(upper - 1.0, upper + 1.0, p.y) * mix(0.80, 0.94, f.state.x);
    let ink = coverage(digits(p)) * f.digits.w;
    let shade = 0.30 * shadow_at(p, vec2f(0.014, 0.042), vec2f(-0.037, 0.14));
    let lit = clamp(luma(abs(c - f.scrim.rgb)) * 1.6, 0.0, 0.9);
    return max(max(water, ink), max(shade, max(lit, f.backdrop_info.y)));
}

// The float that marks the level on the scale: a bead half out of the water
// with a pointer to the marks on its right.
fn with_float(p: vec2f, behind: vec3f) -> vec3f {
    if (f.gauge.w < 0.004) {
        return behind;
    }
    let r = f.gauge.z * (1.0 + 0.28 * f.pointer.w);
    let q = p - f.gauge.xy;
    if (abs(q.y) > r + 26.0 || q.x < -r - 26.0 || q.x > r + 40.0) {
        return behind;
    }
    let ball = length(q) - r;
    let needle = max(abs(q.y) - 0.75, max(-q.x, q.x - r - 16.0));
    var c = behind;
    c *= 1.0 - 0.35 * f.gauge.w * exp(-max(length(q - vec2f(1.5, 4.0)) - r, 0.0) / 5.0);
    let up = normalize(vec3f(q / r, sqrt(max(1.0 - dot(q, q) / (r * r), 0.0)) + 0.001));
    let lit = 0.62 + 0.38 * dot(up, normalize(vec3f(-0.4, -0.8, 0.55)));
    let shine = pow(max(dot(up, normalize(vec3f(-0.35, -0.7, 0.8))), 0.0), 40.0);
    var body = f.ink.rgb * lit + shine * 0.35;
    if (f.state.w > 0.5) {
        body = f.deep.rgb * lit * 1.1 + shine * 0.6;
    }
    // The half under water takes its color.
    body = mix(body, body * mix(f.shallow.rgb, vec3f(1.0), 0.25), smoothstep(-0.6, 0.6, q.y - 0.5));
    c = mix(c, f.ink.rgb, coverage(needle) * 0.75 * f.gauge.w);
    return mix(c, body, coverage(ball) * f.gauge.w);
}
