// Bubbles, drops, spray and dust, drawn over the tank.

struct Particle {
    place: vec4f, // x, y, size, opacity
    shape: vec4f, // kind, stretch, angle, seed
};
@group(1) @binding(0) var<storage, read> particles: array<Particle>;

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

@fragment
fn spark(in: Sprite) -> @location(0) vec4f {
    let particle = particles[in.index];
    let kind = particle.shape.x;
    let r = length(in.q);
    let px = 1.0 / (particle.place.z * f.view.z);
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
    alpha *= particle.place.w * (1.0 - f.state.y);
    return vec4f(color * alpha, alpha);
}
