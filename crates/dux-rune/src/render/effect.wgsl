// `MultiEffect` over a texture: colour adjustment, blur, a shadow and a mask, in one draw.
// Written from what Qt 6 draws, measured with known colours, ramps and edges.

struct Globals { viewport: vec2<f32>, offset: vec2<f32> }
struct Clip { m: vec4<f32>, t: vec4<f32>, rect: vec4<f32>, radii: vec4<f32> }

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> clips: array<Clip>;
@group(0) @binding(2) var<storage, read> paints: array<vec4<f32>>;
@group(1) @binding(0) var source: texture_2d<f32>;
@group(1) @binding(1) var level1: texture_2d<f32>;
@group(1) @binding(2) var level2: texture_2d<f32>;
@group(1) @binding(3) var level3: texture_2d<f32>;
@group(1) @binding(4) var level4: texture_2d<f32>;
@group(1) @binding(5) var level5: texture_2d<f32>;
@group(1) @binding(6) var level6: texture_2d<f32>;
@group(1) @binding(7) var mask: texture_2d<f32>;
@group(1) @binding(8) var smooth_sampler: sampler;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) at: u32,
}

fn place(dev: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(dev.x / globals.viewport.x * 2.0 - 1.0, 1.0 - dev.y / globals.viewport.y * 2.0, 0.0, 1.0);
}

fn corner(i: u32) -> vec2<f32> {
    return vec2<f32>(f32(i & 1u), f32(i >> 1u));
}

@vertex
fn vs_down(@builtin(vertex_index) i: u32, @builtin(instance_index) at: u32) -> Out {
    var o: Out;
    o.pos = place(corner(i) * paints[at].xy);
    o.at = at;
    return o;
}

// A sample with nothing outside the texture, where the sampler would repeat its edge. That stays with `repeated` 1.
fn bounded(t: texture_2d<f32>, texel: vec2<f32>, repeated: f32) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(t));
    let in = clamp(texel + 0.5, vec2<f32>(0.0), vec2<f32>(1.0)) * clamp(size - texel + 0.5, vec2<f32>(0.0), vec2<f32>(1.0));
    return textureSampleLevel(t, smooth_sampler, texel / size, 0.0) * max(in.x * in.y, repeated);
}

// Half the size, and a gaussian on top of what the level before has: 8 texels each way, two to a tap.
@fragment
fn fs_down(in: Out) -> @location(0) vec4<f32> {
    let to_source = paints[in.at + 1u];
    let falloff = -0.5 / (paints[in.at].z * paints[in.at].z);
    let g = exp(falloff * vec4<f32>(0.25, 2.25, 6.25, 12.25));
    let near = g.x + g.y;
    let far = g.z + g.w;
    let offsets = vec4<f32>(-(2.5 * g.z + 3.5 * g.w) / far, -(0.5 * g.x + 1.5 * g.y) / near,
        (0.5 * g.x + 1.5 * g.y) / near, (2.5 * g.z + 3.5 * g.w) / far);
    let weights = vec4<f32>(far, near, near, far) / (2.0 * (near + far));
    let middle = in.pos.xy * 2.0;
    var sum = vec4<f32>(0.0);
    for (var y = 0u; y < 4u; y++) {
        for (var x = 0u; x < 4u; x++) {
            let p = (middle + vec2<f32>(offsets[x], offsets[y])) * to_source.xy + to_source.zw;
            sum += bounded(source, p, paints[in.at].w) * weights[x] * weights[y];
        }
    }
    return sum;
}

@vertex
fn vs(@builtin(vertex_index) i: u32, @builtin(instance_index) at: u32) -> Out {
    let m = paints[at];
    let t = paints[at + 1u];
    let bounds = paints[at + 3u];
    let p = mix(bounds.xy, bounds.zw, corner(i));
    var o: Out;
    o.pos = place(vec2<f32>(m.x * p.x + m.z * p.y, m.y * p.x + m.w * p.y) + t.xy);
    o.local = p;
    o.at = at;
    return o;
}

fn edge(p: vec2<f32>, rect: vec4<f32>, inv: vec4<f32>) -> f32 {
    let k = 1.0 / vec2<f32>(length(inv.xz), length(inv.yw));
    let h = vec2<f32>(0.5);
    let span = clamp((p - rect.xy) * k, -h, h) + clamp((rect.zw - p) * k, -h, h);
    return max(span.x, 0.0) * max(span.y, 0.0);
}

fn rounded(p: vec2<f32>, rect: vec4<f32>, radii: vec4<f32>, inv: vec4<f32>) -> f32 {
    let half = (rect.zw - rect.xy) * 0.5;
    let c = p - (rect.xy + rect.zw) * 0.5;
    let side = select(radii.wx, radii.zy, c.x > 0.0);
    let r = select(side.y, side.x, c.y > 0.0);
    let q = abs(c) - half + r;
    let box = edge(p, rect, inv);
    if r <= 0.0 || q.x <= 0.0 || q.y <= 0.0 { return box; }
    let len = length(q);
    let n = q / len * sign(c);
    let slope = length(vec2<f32>(inv.x * n.x + inv.y * n.y, inv.z * n.x + inv.w * n.y));
    return min(box, clamp(0.5 - (len - r) / slope, 0.0, 1.0));
}

// The source at `p`, in its own unscaled pixels, as blurred as the weights say.
fn blurred(p: vec2<f32>, size: vec4<f32>, near: vec4<f32>, far: vec4<f32>) -> vec4<f32> {
    var c = vec4<f32>(0.0);
    if near.x > 0.0 { c += near.x * bounded(source, p / size.xy * vec2<f32>(textureDimensions(source)), size.w); }
    let q = p + size.z;
    if near.y > 0.0 { c += near.y * bounded(level1, q / 2.0, size.w); }
    if near.z > 0.0 { c += near.z * bounded(level2, q / 4.0, size.w); }
    if near.w > 0.0 { c += near.w * bounded(level3, q / 8.0, size.w); }
    if far.x > 0.0 { c += far.x * bounded(level4, q / 16.0, size.w); }
    if far.y > 0.0 { c += far.y * bounded(level5, q / 32.0, size.w); }
    if far.z > 0.0 { c += far.z * bounded(level6, q / 64.0, size.w); }
    return c;
}

fn ramp(low: f32, high: f32, v: f32) -> f32 {
    let t = clamp((v - low) / max(high - low, 0.0001), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let m = paints[in.at];
    let t = paints[in.at + 1u];
    let rect = paints[in.at + 2u];
    let clip = paints[in.at + 4u];
    let dev = in.pos.xy;
    if dev.x < clip.x || dev.y < clip.y || dev.x >= clip.z || dev.y >= clip.w { return vec4<f32>(0.0); }
    let flags = paints[in.at + 5u];
    let adjust = paints[in.at + 6u];
    let tint = paints[in.at + 7u];
    let near = paints[in.at + 8u];
    let far = paints[in.at + 9u];
    let size = paints[in.at + 10u];
    let shadow = paints[in.at + 13u];
    let offset = paints[in.at + 14u];

    let span = rect.zw - rect.xy;
    let to_source = size.xy / span;
    let p = (in.local - rect.xy) * to_source;
    var c: vec4<f32>;
    if near.x == 1.0 {
        // Unblurred, the edge is the item's and not a texel's.
        let inv = vec4<f32>(m.w, -m.y, -m.z, m.x) / (m.x * m.w - m.y * m.z);
        c = textureSampleLevel(source, smooth_sampler, p / size.xy, 0.0);
        if flags.y != 0.0 {
            c *= edge(in.local, rect, inv);
        } else {
            let inside = (in.local >= rect.xy - 0.001) & (in.local < rect.zw - 0.001);
            c *= f32(all(inside));
        }
    } else {
        c = blurred(p, size, near, far);
    }
    // Contrast, brightness, colorization, saturation. The last mixes with the grey from before the third.
    let grey_point = vec3<f32>(0.5 * c.a);
    var rgb = (c.rgb - grey_point) * (1.0 + adjust.y) + grey_point + adjust.x * c.a;
    let grey = dot(rgb, vec3<f32>(0.299, 0.587, 0.114));
    rgb = mix(rgb, grey * tint.rgb, adjust.w * tint.a);
    rgb = mix(vec3<f32>(grey), rgb, 1.0 + adjust.z);
    // Before the blend, as the target has no room above one.
    c = vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), c.a);

    if shadow.a > 0.0 {
        let middle = size.xy * 0.5;
        let at = (p - middle - offset.xy * to_source) / offset.z + middle;
        let s = blurred(at, size, paints[in.at + 11u], paints[in.at + 12u]).a;
        // Not quite "under": as in Qt, a translucent source gives way to it.
        c = mix(c, vec4<f32>(shadow.rgb, 1.0) * shadow.a, s * (1.0 - c.a));
    }
    if flags.z != 0.0 {
        let limits = paints[in.at + 15u];
        let v = textureSampleLevel(mask, smooth_sampler, p / size.xy, 0.0).a;
        let keep = ramp(limits.x, limits.y, v) * (1.0 - ramp(limits.z, limits.w, v));
        c *= select(keep, 1.0 - keep, flags.z < 0.0);
    }
    var cover = flags.x;
    var node = u32(flags.w);
    while node != 0u {
        let n = clips[node];
        let q = vec2<f32>(n.m.x * dev.x + n.m.z * dev.y, n.m.y * dev.x + n.m.w * dev.y) + n.t.xy;
        cover *= rounded(q, n.rect, n.radii, n.m);
        node = u32(n.t.z);
    }
    return c * cover;
}
