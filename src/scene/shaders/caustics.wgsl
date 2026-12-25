// Light focused by the waves onto the wall behind the water.
//
// A grid of rays enters through the surface and lands on the wall, bent by the
// slope of the wave it went through. Where rays bunch up the light is stronger:
// each triangle's brightness is how much it shrank on the way (Evan Wallace's
// method), so no light is made up or lost. Red, green and blue bend slightly
// differently, which puts color on the edges.

struct Ray {
    @builtin(position) clip: vec4f,
    @location(0) rest: vec2f,
    @location(1) tint: vec3f,
    @location(2) above: f32,
};

@vertex
fn ray(@builtin(vertex_index) index: u32, @builtin(instance_index) copy: u32) -> Ray {
    // Columns and rows of the grid.
    let cells = f.fade.zw;
    let stride = u32(cells.x) + 1u;
    let grid = vec2f(f32(index % stride), f32(index / stride)) / cells;
    let reflected = copy == 3u;
    let margin = 90.0;
    let x = mix(-margin, f.view.x + margin, grid.x);
    let reach = select(max(f.view.y - f.water.x, 0.0) + 90.0, 330.0, reflected);
    let depth = grid.y * reach;

    // Rays that land deeper entered farther from the wall.
    let entry = vec2f(x, depth * 0.62);
    let edge = edge_at(x);
    // The mirror image on the dry wall comes from the long waves only.
    var slope = swell(entry, select(8, 3, reflected)) * f.water.w;
    slope.x += edge.slope * exp(-entry.y / 160.0) * 1.5;

    var bend = 0.36;
    var tint = vec3f(1.0);
    if (reflected) {
        bend = 0.62;
        tint *= sq(1.0 - grid.y);
    } else {
        bend *= 1.0 + (f32(copy) - 1.0) * 0.045;
        tint = vec3f(f32(copy == 0u), f32(copy == 1u), f32(copy == 2u));
    }
    let shift = slope * bend * depth;
    let on_wall = vec2f(x - shift.x, depth - shift.y * 0.7);
    let y = select(edge.back + on_wall.y, edge.back - on_wall.y, reflected);

    var out: Ray;
    out.clip = vec4f(vec2f(on_wall.x, y) / f.view.xy * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
    out.rest = vec2f(x, depth);
    out.tint = tint;
    out.above = select(-1.0, 1.0, reflected);
    return out;
}

@fragment
fn light(in: Ray) -> @location(0) vec4f {
    let dx = dpdx(in.rest);
    let dy = dpdy(in.rest);
    let focus = abs(dx.x * dy.y - dx.y * dy.x) / (f.misc.x * f.misc.x);
    return vec4f(min(focus, 9.0) * in.tint, 1.0);
}
