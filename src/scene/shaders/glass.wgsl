// Panes of glass in front of the scene. Comes after present.wgsl, whose `seen`
// tells what the scene looks like at any point: that's what gets bent.

struct Pane {
    rect: vec4f,  // left, top, width, height
    other: vec4f, // a second shape that's one with the first; no width, none
    form: vec4f,  // both radii, how far they flow into each other, opacity
    bend: vec4f,  // width of the curved edge, how far it shifts, dispersion, unevenness
    body: vec4f,  // brightest it gets, veil, magnification, frost
    light: vec4f, // rim, shadow, slab shift x, y
    song: vec4f,  // where the song in it starts (below 0, none), middle and radius of its record, end of its cover
};
@group(2) @binding(0) var<storage, read> panes: array<Pane>;

// Room around a pane for its shadow.
const AROUND = 34.0;

struct Glass {
    @builtin(position) clip: vec4f,
    @location(0) p: vec2f,
    @location(1) @interpolate(flat) index: u32,
};

// What a pane takes up with everything that belongs to it.
fn whole(it: Pane) -> vec4f {
    if (it.other.z <= 0.0) {
        return it.rect;
    }
    let low = min(it.rect.xy, it.other.xy);
    return vec4f(low, max(it.rect.xy + it.rect.zw, it.other.xy + it.other.zw) - low);
}

@vertex
fn pane(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Glass {
    let all = whole(panes[index]);
    let uv = vec2f(f32(corner & 1u), f32(corner >> 1u));
    let p = mix(all.xy - AROUND, all.xy + all.zw + AROUND, uv);
    return Glass(vec4f(p / f.view.xy * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), p, index);
}

struct Shape {
    d: f32,    // distance to the edge, negative inside
    n: vec2f,  // the way out
    edge: f32, // how much of it is curved
};

// `soft` is how much would be curved with enough room. It also rounds the directions
// more than the shape, so they turn smoothly.
fn rounded(p: vec2f, rect: vec4f, radius: f32, soft: f32) -> Shape {
    let half = rect.zw * 0.5;
    let q = p - rect.xy - half;
    let least = min(half.x, half.y);
    let r = min(radius, least);
    let a = abs(q) - half + r;
    let d = length(max(a, vec2f(0.0))) + min(max(a.x, a.y), 0.0) - r;
    let b = abs(q) - half + min(max(r, soft), least);
    let o = max(b, vec2f(0.0));
    var n = select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), b.x > b.y);
    if (dot(o, o) > 1e-6) {
        n = normalize(o);
    }
    return Shape(d, n * select(vec2f(-1.0), vec2f(1.0), q >= vec2f(0.0)), min(soft, least * 0.9));
}

fn shape_of(p: vec2f, it: Pane) -> Shape {
    let a = rounded(p, it.rect, it.form.x, it.bend.x);
    if (it.other.z <= 0.0) {
        return a;
    }
    let b = rounded(p, it.other, it.form.y, it.bend.x);
    let k = max(it.form.z, 0.01);
    let h = max(k - abs(a.d - b.d), 0.0) / k;
    let t = clamp(0.5 + 0.5 * (b.d - a.d) / k, 0.0, 1.0);
    // Where they flow together it gets further slower, which would widen the rim, and
    // in between there's no way out.
    let n = mix(b.n, a.n, t);
    let d = (min(a.d, b.d) - h * h * k * 0.25) / max(length(n), 0.3);
    return Shape(d, n, mix(b.edge, a.edge, t));
}

const HUES = 7;

// Glass bends blue more than red. A few hues are enough for a smooth spread:
// this is how much of each color is in the one at `x`, from red to blue.
fn hue(x: f32) -> vec3f {
    return max(vec3f(0.0), 1.0 - abs(vec3f(x) - vec3f(0.16, 0.5, 0.84)) / 0.36);
}

// What a pane shows at `p`, inside of `s`, spread over up to this many hues.
fn face(p: vec2f, s: Shape, it: Pane, most_hues: i32) -> vec3f {
    let depth = max(-s.d, 0.0);
    let middle = it.rect.xy + it.rect.zw * 0.5;
    let curve = clamp(1.0 - depth / max(s.edge, 0.5), 0.0, 1.0);
    // As on a rounded edge: gentle at first, then steep.
    let far = it.bend.y * s.edge / max(it.bend.x, 0.5);
    let push = far * (1.0 - sqrt(max(1.0 - curve * curve, 0.0)));
    // Further in it's a thick slab, with a face that isn't quite even.
    let deep = 1.0 - curve * curve * curve;
    let uneven = vec2f(noise(p / 46.0 + 5.0), noise(p / 46.0 + 41.0)) - 0.5;
    let base = middle + (p - middle) * mix(1.0, it.body.z, deep) + (it.light.zw + uneven * it.bend.w) * deep;
    let shift = base - p + s.n * push;
    // The colors part mostly along the edge. Further in, small bright things would
    // fall apart into specks.
    let parts = ((base - p) * 0.3 + s.n * push) * it.bend.z;
    let frost = it.body.w * deep;
    // Where they're hardly apart, or what's behind is a blur, three can't be told
    // from more. That's most of any pane.
    let close = dot(parts, parts) * f.view.z * f.view.z < 6.0 || f.state.y > 0.99;
    let hues = select(most_hues, min(most_hues, 3), close);
    var c = vec3f(0.0);
    if (hues > 1) {
        var sum = vec3f(0.0);
        for (var ix = 0; ix < hues; ix++) {
            let x = (f32(ix) + 0.5) / f32(hues);
            let w = hue(x);
            c += seen_through(p + shift + parts * (x * 2.0 - 1.0), frost).rgb * w;
            sum += w;
        }
        c /= sum;
    } else {
        c = seen_through(p + shift, frost).rgb;
    }

    // Lines of light come out crisper than behind it.
    let crisp = max(c - textureSampleLevel(blurred, clamped, base / f.view.xy, 0.0).rgb, vec3f(0.0));
    let edge = curve * curve;
    if (f.state.w > 0.5) {
        // Dark text goes on it: never too dark, except at the edge. Milk rather than
        // smoke, or it would look dirty.
        c = c * 0.94 + crisp * 0.7;
        let white = mix(f.air_low.rgb, vec3f(1.0), 0.8);
        let least = (0.98 - 1.4 * it.body.x) * (1.0 - edge);
        let bright = luma(c);
        c = mix(c, white, clamp((least - bright) / max(luma(white) - bright, 0.01), 0.0, 1.0));
        c = mix(c, white, (0.18 + it.body.y) * (1.0 - 0.7 * edge));
    } else {
        // Light text does: never too bright, and bluer in the shade.
        c = c * 0.62 + crisp * 2.0;
        let bright = max(luma(c), 1e-4);
        let most = mix(it.body.x, 0.75, edge * edge);
        let shaded = most * (1.0 - exp(-bright / most));
        let blue = f.mid.rgb / luma(f.mid.rgb);
        c = mix(c / bright, blue, 0.75 * (1.0 - shaded / bright)) * shaded;
        c = mix(c, f.air_low.rgb * 0.7, it.body.y);
    }
    if (it.song.x >= 0.0) {
        c = poured(p, it, c);
    }
    return with_rim(p, c, s, whole(it), it.light.x, 1.0);
}

// The light a pane catches at its edge.
fn with_rim(p: vec2f, behind: vec3f, s: Shape, rect: vec4f, rim: f32, sheen: f32) -> vec3f {
    let depth = max(-s.d, 0.0);
    let q = (p - rect.xy - rect.zw * 0.5) / (rect.zw * 0.5);
    let around = seen(p + s.n * 12.0).rgb;
    let env = sqrt(luma(around));
    let tint = mix(vec3f(1.0), around / max(max(max(around.r, around.g), around.b), 1e-3), 0.30);
    let sweep = dot(q, vec2f(-0.5, -0.5));
    let here = pow(clamp(sweep, 0.0, 1.0), 1.4);
    let there = pow(clamp(-sweep, 0.0, 1.0), 1.4);
    // The rounded edge gathers some of the light around it in a band along it.
    let band = exp(-sq((depth - s.edge * 0.30) / (s.edge * 0.11)));
    var c = behind + band * around * (here * here * 0.35 + there * there * 0.70) * sheen;
    // The rim: a hair of light, strongest at the corners that face it and away.
    let lit = 0.10 + 0.95 * here + 0.70 * there;
    let hair = vec3f(depth) - vec3f(0.50, 0.55, 0.62);
    let line = exp(-hair * hair / sq(0.55));
    c = c * (1.0 - mix(0.30, 0.07, f.state.w) * exp(-sq((depth - 2.6) / 1.8)));
    return c + tint * line * lit * rim * (0.45 + 1.1 * env);
}

fn finished(c: vec3f, at: vec2f) -> vec3f {
    let grain = hash21(at + fract(f.view.w) * 61.0) - 0.5;
    return encode(shoulder(c)) + grain * mix(1.6, 1.2, f.state.w) / 255.0;
}

// How dark it gets below something this far away. Less in the light theme, where
// it would look like dirt.
fn shadow(strength: f32, d: f32) -> f32 {
    return strength * mix(1.0, 0.4, f.state.w) * exp(-sq(max(d + 6.0, 0.0) / 17.0));
}

// Something the scene can't bend is under it (a video): it only darkens that,
// apart from the rim.
fn density(p: vec2f, s: Shape) -> f32 {
    let there = seen(p).a;
    return mix(mix(0.62, 1.0, smoothstep(4.0, 0.0, -s.d)), 1.0, there);
}

@fragment
fn glass(in: Glass) -> @location(0) vec4f {
    let it = panes[in.index];
    let s = shape_of(in.p, it);
    let inside = clamp(0.5 - s.d * f.view.z, 0.0, 1.0);
    let under = shadow(it.light.y, shape_of(in.p - vec2f(0.0, 7.0), it).d) * (1.0 - inside);
    if (inside < 0.002) {
        return vec4f(0.0, 0.0, 0.0, under * it.form.w);
    }
    let there = inside * density(in.p, s);
    let c = finished(face(in.p, s, it, HUES), in.clip.xy);
    return vec4f(c * there, there + under) * it.form.w;
}

// ---- The bar that goes from page to page ----------------------------------------

const ITEMS = 5;
const ICON = 25.0;

struct Bar {
    @builtin(position) clip: vec4f,
    @location(0) p: vec2f,
};

@vertex
fn bar(@builtin(vertex_index) corner: u32) -> Bar {
    let uv = vec2f(f32(corner & 1u), f32(corner >> 1u));
    let p = mix(f.nav_bar.xy - AROUND, f.nav_bar.xy + f.nav_bar.zw + AROUND, uv);
    return Bar(vec4f(p / f.view.xy * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), p);
}

fn turn(p: vec2f, angle: f32) -> vec2f {
    let c = cos(angle);
    let s = sin(angle);
    return vec2f(c * p.x - s * p.y, s * p.x + c * p.y);
}

fn box(p: vec2f, half: vec2f, r: f32) -> f32 {
    let q = abs(p) - half + r;
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Grows to full size with a little spring, later for later parts.
fn sprout(t: f32, late: f32) -> f32 {
    let x = clamp((t - late) / (1.0 - late), 0.0, 1.0);
    return 1.0 - exp(-6.0 * x) * cos(9.0 * x) * (1.0 - x);
}

// A symbol in a square of 24 around the middle: the distance to its ink and to
// the part of it that lights up. `t` runs from 0 to 1 while it shows off.
fn symbol(ix: i32, p: vec2f, t: f32, value: f32) -> vec2f {
    let rest = 1.0 - t;
    switch ix {
        case 0: {
            // A stopwatch with water in it.
            let q = p - vec2f(0.0, 1.3);
            let ring = abs(length(q) - 8.7) - 1.15;
            let crown = box(p - vec2f(0.0, -10.6), vec2f(2.7, 1.25), 1.2);
            let tilt = sin(t * 15.0) * rest * rest * 0.55;
            let level = mix(4.6, -4.6, value);
            let surface = level + q.x * tilt + sin(q.x * 0.9 + t * 20.0) * rest * 0.9;
            let water = max(length(q) - 5.7, surface - q.y);
            return vec2f(min(ring, crown), water);
        }
        case 1: {
            // A list, with the first thing on it done.
            var ink = 99.0;
            for (var row = 0; row < 3; row++) {
                let y = f32(row - 1) * 7.0;
                let long = sprout(t, 0.18 * f32(row)) * select(6.6, 4.9, row == 2);
                ink = min(ink, box(p - vec2f(-2.7 + long, y), vec2f(max(long, 1.4), 1.45), 1.45));
                if (row > 0) {
                    ink = min(ink, box(p - vec2f(-8.4, y), vec2f(2.2), 0.9));
                }
            }
            let pop = 1.0 + 0.5 * sin(min(t * 2.0, 1.0) * PI);
            return vec2f(ink, box((p - vec2f(-8.4, -7.0)) / pop, vec2f(2.4), 1.0) * pop);
        }
        case 2: {
            // Bars, one of them the best day.
            let full = array<f32, 4>(4.2, 6.8, 9.6, 5.6);
            var ink = 99.0;
            var best = 99.0;
            for (var ix = 0; ix < 4; ix++) {
                let half = full[ix] * mix(0.25, 1.0, sprout(t, 0.12 * f32(ix)));
                let d = box(p - vec2f((f32(ix) - 1.5) * 5.6, 9.6 - half), vec2f(1.75, max(half, 1.75)), 1.7);
                if (ix == 2) {
                    best = d;
                } else {
                    ink = min(ink, d);
                }
            }
            return vec2f(ink, best);
        }
        case 3: {
            // A record, turning, with the light on its grooves.
            let q = turn(p, -0.78 - TAU * (1.0 - rest * rest * rest));
            let r = length(q);
            let off = abs(atan2(q.y, abs(q.x))) * r;
            let grooves = min(max(abs(r - 6.1) - 0.45, off - 2.6), max(abs(r - 8.2) - 0.45, off - 3.6));
            let disc = max(max(r - 10.3, 4.2 - r), -grooves);
            return vec2f(disc, max(r - 3.1, 0.95 - r));
        }
        default: {
            // A cog.
            let q = turn(p, 0.7854 * (1.0 - exp(-5.0 * t) * cos(10.0 * t) * rest));
            let angle = atan2(q.y, q.x);
            let sector = TAU / 8.0;
            let folded = turn(q, -sector * round(angle / sector));
            let tooth = box(folded - vec2f(8.3, 0.0), vec2f(2.6, 2.0), 1.1);
            let body = length(q) - 7.7;
            let k = 1.6;
            let h = max(k - abs(tooth - body), 0.0) / k;
            return vec2f(max(min(tooth, body) - h * h * k * 0.25, 4.4 - length(q)), length(q) - 2.5);
        }
    }
}

fn nav_pane() -> Pane {
    var it: Pane;
    it.rect = f.nav_bar;
    it.other = vec4f(0.0);
    it.form = vec4f(f.nav_look.x, 0.0, 0.0, 1.0);
    it.bend = vec4f(24.0, 26.0, 0.2, 26.0);
    it.body = vec4f(0.13, 0.12, 1.0, 0.0);
    it.light = vec4f(1.0, 0.3, 10.0, -11.0);
    it.song = vec4f(-1.0, 0.0, 0.0, 0.0);
    return it;
}

// The bar without its lens, and the scene around it.
fn bar_at(p: vec2f, hues: i32) -> vec3f {
    let it = nav_pane();
    let s = rounded(p, it.rect, it.form.x, it.bend.x);
    let inside = clamp(0.5 - s.d * f.view.z, 0.0, 1.0);
    var c: vec3f;
    if (inside < 0.002) {
        return seen(p).rgb * (1.0 - shadow(it.light.y, rounded(p - vec2f(0.0, 7.0), it.rect, it.form.x, 1.0).d));
    }
    // Symbols go over what the eye sees, not over light many times as bright.
    c = shoulder(face(p, s, it, hues));
    // Each page's symbol.
    let across = p - f.nav_look.zw;
    let step = f.nav_look.y;
    let ix = clamp(i32(floor(across.y / step + 0.5)), 0, ITEMS - 1);
    let state = f.nav_items[ix];
    let big = ICON / 24.0;
    let q = vec2f(across.x, across.y - f32(ix) * step) / big;
    let d = symbol(ix, q, state.y, state.w) * big;
    let ink = clamp(vec2f(0.5) - d * f.view.z, vec2f(0.0), vec2f(1.0));
    // The part that lights up sends some of that into the glass around it.
    let light = f.nav_light.rgb;
    let reach = exp(-max(d.y, 0.0) / 5.0) * smoothstep(24.0, 12.0, abs(q.y));
    c += light * reach * 0.16 * state.x * (1.0 - f.state.w);
    // Dark ink on pale glass has to be denser to look as strong as the opposite.
    let rest = mix(vec2f(0.66, 0.36), vec2f(0.84, 0.56), f.state.w);
    c = mix(c, f.ink.rgb, ink.x * mix(rest.x, 1.0, max(state.x, state.z)));
    return mix(c, mix(f.ink.rgb, light, state.x), ink.y * mix(rest.y, 1.0, state.x));
}

@fragment
fn nav(in: Bar) -> @location(0) vec4f {
    let p = in.p;
    let bar = rounded(p, f.nav_bar, f.nav_look.x, 24.0);
    let inside_bar = clamp(0.5 - bar.d * f.view.z, 0.0, 1.0);
    // The lens: a tile at rest, clear glass on its way. Larger then, it's as round.
    let clear = f.nav_state.x;
    let half = f.nav_lens.zw;
    let lens_rect = vec4f(f.nav_lens.xy - half, half * 2.0);
    let least = min(half.x, half.y);
    let s = rounded(p, lens_rect, mix(f.nav_state.w, least * 0.7, clear), least);
    let inside = clamp(0.5 - s.d * f.view.z, 0.0, 1.0);

    let under = shadow(0.3, rounded(p - vec2f(0.0, 7.0), f.nav_bar, f.nav_look.x, 1.0).d) * (1.0 - inside_bar);
    var c = vec3f(0.0);
    var alpha = under;
    if (inside_bar > 0.002) {
        c = bar_at(p, HUES) * inside_bar;
        alpha = max(inside_bar, under);
    }
    if (inside > 0.002) {
        let depth = max(-s.d, 0.0);
        let curve = clamp(1.0 - depth / (least * 0.95), 0.0, 1.0);
        let push = -least * 0.85 * clear * (1.0 - sqrt(max(1.0 - curve * curve, 0.0)));
        let middle = f.nav_lens.xy;
        let shift = (middle - p) * 0.10 * clear + s.n * push;
        var through = vec3f(0.0);
        if (clear > 0.01) {
            var sum = vec3f(0.0);
            for (var ix = 0; ix < HUES; ix++) {
                let x = (f32(ix) + 0.5) / f32(HUES);
                let w = hue(x);
                through += bar_at(p + shift * (1.0 + 0.34 * (x * 2.0 - 1.0)), 1) * w;
                sum += w;
            }
            through /= sum;
        } else {
            through = bar_at(p, 1);
        }
        // At rest it's lit from inside.
        let q = (p - middle) / half;
        let warm = mix(f.mid.rgb, f.shallow.rgb, 0.5);
        let fill = (0.20 + 0.30 * exp(-dot(q, q) * 1.3)) * (1.0 - clear) * f.nav_state.y;
        // Behind dark symbols light can only be a tint, or it would wash them out.
        let tint = mix(vec3f(1.0), warm / max(max(warm.r, warm.g), warm.b), fill * 1.3);
        through = mix(through + warm * fill, through * tint, f.state.w);
        through = with_rim(p, through, s, lens_rect, mix(0.55, 1.15, clear), clear);
        c = mix(c, through, inside);
        alpha = max(alpha, inside);
    }
    let cover = max(inside, inside_bar);
    c = finished(c / max(cover, 1e-3), in.clip.xy) * cover;
    return vec4f(c, alpha) * f.nav_state.z;
}
