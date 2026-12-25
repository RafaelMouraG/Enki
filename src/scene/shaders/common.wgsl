// Shared by every pass. Positions are logical pixels, y down; colors are
// linear light. Prepended to the other files by gpu.rs.

const TAU = 6.28318530718;
const PI = 3.14159265359;

struct Frame {
    view: vec4f,          // logical width, height, device scale, time
    water: vec4f,         // level, eye height, perspective, liveliness
    state: vec4f,         // frost, calm, flash, light mode
    backdrop: vec4f,      // uv scale, uv offset
    backdrop_info: vec4f, // kind (0 plain, 1 image, 2 see-through), dim, softness (mip), clock weight
    backdrop_was: vec4f,  // the previous background's uv scale and offset
    fade: vec4f,          // how far the new background is in, kind of the previous, ray grid
    drift: vec4f,         // noise offsets, slow to fast
    phases: array<vec4f, 2>,
    air_top: vec4f,
    air_low: vec4f,
    shallow: vec4f,
    mid: vec4f,
    deep: vec4f,
    glow: vec4f,
    ink: vec4f,
    ink_wet: vec4f,
    scrim: vec4f,
    digits: vec4f,        // center x, center y, em, opacity
    gauge: vec4f,         // x, y, radius, opacity
    pointer: vec4f,       // x, y, presence, float grabbed
    misc: vec4f,          // width of a caustics texel, rain, rain clock, beads on the floor
    nav_bar: vec4f,       // the bar of pages: left, top, width, height
    nav_look: vec4f,      // its radius, step between symbols, and where the first one is
    nav_lens: vec4f,      // center and half size
    nav_state: vec4f,     // how clear the lens is, its light at rest, opacity of it all, its radius at rest
    nav_light: vec4f,     // the color of what's lit
    nav_items: array<vec4f, 5>,  // lit, motion, hover, value
    song: vec4f,          // how much of it is over, how much it moves, if the first is known, height of its waves
    song_flow: vec4f,     // where its noise is, phases of two waves, turn of the record
    song_lit: vec4f,      // the line at its front
    song_shallow: vec4f,
    song_mid: vec4f,
    song_deep: vec4f,
    song_veins: vec4f,
    slots: array<vec4f, 8>,      // from, to, morph, x (ems)
    slot_extra: array<vec4f, 8>, // opacity, rise (ems)
};

@group(0) @binding(0) var<uniform> f: Frame;
@group(0) @binding(1) var clamped: sampler;
@group(0) @binding(2) var waves: texture_2d<f32>;
@group(0) @binding(3) var glyphs: texture_2d_array<f32>;
@group(0) @binding(4) var backdrop: texture_2d<f32>;
@group(0) @binding(5) var backdrop_before: texture_2d<f32>;

fn sq(x: f32) -> f32 { return x * x; }
fn luma(c: vec3f) -> f32 { return dot(c, vec3f(0.2126, 0.7152, 0.0722)); }

fn hash21(p: vec2f) -> f32 {
    var q = fract(p * vec2f(0.1031, 0.1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}

fn hash22(p: vec2f) -> vec2f {
    var q = fract(vec3f(p.xyx) * vec3f(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.xx + q.yz) * q.zy);
}

// Value noise that repeats every 256 cells, so drifting offsets can wrap.
fn noise(p: vec2f) -> f32 {
    let cell = floor(p);
    let t = p - cell;
    let s = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let wrap = vec2f(256.0);
    let a = cell - wrap * floor(cell / wrap);
    let b = a + 1.0 - wrap * step(wrap, a + 1.0);
    return mix(
        mix(hash21(a), hash21(vec2f(b.x, a.y)), s.x),
        mix(hash21(vec2f(a.x, b.y)), hash21(b), s.x),
        s.y,
    );
}

fn fbm(p: vec2f) -> f32 {
    return noise(p) * 0.5333 + noise(p * 2.0 + 17.0) * 0.2667 + noise(p * 4.0 + 43.0) * 0.1333
        + noise(p * 8.0 + 91.0) * 0.0667;
}

struct Edge {
    front: f32, // where the water touches the front glass
    back: f32,  // where it touches the wall
    slope: f32,
};

fn edge_at(x: f32) -> Edge {
    let w = textureSampleLevel(waves, clamped, vec2f(x / f.view.x, 0.5), 0.0);
    let level = f.water.x;
    return Edge(level - w.x, mix(level, f.water.y, f.water.z) - w.y, w.z);
}

// Slope of the surface as seen from above, `p.y` going from the wall to the
// front. Sharp crests, wide troughs; each wave rides on the previous ones.
fn swell(p: vec2f, octaves: i32) -> vec2f {
    var k = TAU / 250.0;
    var steep = 0.30;
    var q = p;
    var slope = vec2f(0.0);
    for (var i = 0; i < octaves; i++) {
        // Crossing waves, none straight at the glass: those would draw level
        // stripes on the wall.
        let angle = sin(f32(i) * 2.39996 + 0.5) * 0.95;
        let dir = vec2f(cos(angle), sin(angle)) * select(1.0, -1.0, (i & 1) == 1);
        let phase = dot(dir, q) * k - f.phases[i / 4][i % 4];
        let d = exp(sin(phase) - 1.0) * cos(phase) * steep;
        slope += dir * d;
        q -= dir * d * 0.30 / k;
        k *= 1.36;
        steep *= 0.83;
    }
    return slope;
}

struct Screen {
    @builtin(position) clip: vec4f,
    @location(0) p: vec2f,
};

// One triangle covering the window.
@vertex
fn fullscreen(@builtin(vertex_index) index: u32) -> Screen {
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return Screen(vec4f(uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), uv * f.view.xy);
}
