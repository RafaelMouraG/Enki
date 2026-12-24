// Bubbles, drops, spray and dust, drawn over the tank, and the beads on its floor.

struct Particle {
    place: vec4f, // x, y, size, opacity
    shape: vec4f, // kind, stretch, angle, seed (how full it is, for a bead)
};
@group(1) @binding(0) var<storage, read> particles: array<Particle>;

const BEAD = 4.0;

struct Sprite {
    @builtin(position) clip: vec4f,
    @location(0) q: vec2f,
    @location(1) @interpolate(flat) index: u32,
    @location(2) p: vec2f,
};

@vertex
fn sprite(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Sprite {
    let particle = particles[index];
    let uv = vec2f(f32(corner & 1u), f32(corner >> 1u)) * 2.0 - 1.0;
    let q = uv * 2.4;
    let stretch = particle.shape.y;
    let along = vec2f(cos(particle.shape.z), sin(particle.shape.z));
    let local = q * particle.place.z * vec2f(stretch, 1.0 / sqrt(stretch));
    let p = particle.place.xy + along * local.x + vec2f(-along.y, along.x) * local.y;
    return Sprite(vec4f(p / f.view.xy * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), q, index, p);
}

// Glass, filled up to `level` with what the digits are made of. Premultiplied.
fn bead(q: vec2f, p: vec2f, px: f32, level: f32) -> vec4f {
    let light_mode = f.state.w;
    let r = length(q);
    let ball = clamp((1.0 - r) / px + 0.5, 0.0, 1.0);
    let up = vec3f(q, sqrt(max(1.0 - r * r, 0.0)));
    let lit = 0.60 + 0.40 * dot(up, normalize(vec3f(-0.4, -0.8, 0.55)));
    let shine = pow(max(dot(up, normalize(vec3f(-0.35, -0.7, 0.8))), 0.0), 36.0);

    // It's under water most of the time, and takes its color.
    let depth = p.y - edge_at(p.x).front;
    let under = smoothstep(-1.0, 1.0, depth);
    let absorbed = mix(vec3f(1.0), exp(-(1.0 - f.shallow.rgb) * (0.10 + max(depth, 0.0) / 900.0)), under);

    // What's in it, with a level surface a little brighter than the rest.
    let line = 1.0 - 2.0 * level;
    let filled = ball * clamp((q.y - line) / px + 0.5, 0.0, 1.0) * step(0.004, level);
    let full = smoothstep(0.97, 1.0, level);
    let ink = mix(f.ink.rgb, f.ink_wet.rgb, under);
    var solid = ink * absorbed * lit + f.glow.rgb * shine * mix(0.35, 0.5, light_mode) * full;
    solid += f.glow.rgb * absorbed * exp(-sq((q.y - line) / (1.6 * px))) * 0.25 * (1.0 - full) * (1.0 - light_mode);

    // The glass: a rim that catches the light above and passes it on below.
    let rim = ball * smoothstep(1.0 - 3.4 * px, 1.0 - 0.8 * px, r);
    let catches = 0.42 + 0.38 * max(-dot(q, normalize(vec2f(0.4, 0.8))), 0.0) + 0.16 * max(dot(q, normalize(vec2f(0.4, 0.8))), 0.0);
    let glass = mix(f.glow.rgb * absorbed, f.ink.rgb, light_mode);
    let empty = (rim * catches + ball * shine * 0.5) * (1.0 - filled);

    // It darkens the floor it lies on.
    let resting = length((q - vec2f(0.0, 0.95)) * vec2f(0.80, 2.4));
    let shade = 0.34 * exp(-sq(resting) * 1.3) * (1.0 - ball) * mix(0.35, 1.0, level) * mix(1.0, 0.5, light_mode);

    let alpha = filled + empty * (1.0 - filled);
    let color = solid * filled + glass * empty;
    return vec4f(color, alpha + shade * (1.0 - alpha));
}

@fragment
fn spark(in: Sprite) -> @location(0) vec4f {
    let particle = particles[in.index];
    let kind = particle.shape.x;
    let r = length(in.q);
    let px = 1.0 / (particle.place.z * f.view.z);
    let presence = particle.place.w * (1.0 - f.state.y);
    if (kind == BEAD) {
        return bead(in.q, in.p, px, particle.shape.w) * presence;
    }
    let body = clamp((1.0 - r) / px + 0.5, 0.0, 1.0);
    let light = f.glow.rgb;
    var alpha = 0.0;
    var color = light;
    if (kind < 0.5) {
        // Bubble: a thin bright shell, a highlight, almost nothing inside.
        let shell = body * smoothstep(0.45, 1.0, r);
        let shine = exp(-dot(in.q - vec2f(-0.35, -0.42), in.q - vec2f(-0.35, -0.42)) * 14.0);
        alpha = clamp(shell * 0.55 + shine * 0.85 + body * 0.06, 0.0, 1.0);
    } else if (kind < 2.5) {
        // Drop: bright, darker toward the tail it leaves.
        let shine = exp(-dot(in.q - vec2f(0.3, -0.3), in.q - vec2f(0.3, -0.3)) * 5.0);
        color = mix(f.shallow.rgb, light, 0.45 + 0.55 * shine);
        alpha = body * 0.82;
    } else {
        let line = edge_at(in.p.x).front;
        alpha = exp(-r * r * 2.2) * 0.34 * step(line, in.p.y);
    }
    if (f.state.w > 0.5 && kind > 0.5 && kind < 2.5) {
        color = mix(f.deep.rgb, light, 0.35);
    }
    alpha *= presence;
    return vec4f(color * alpha, alpha);
}
