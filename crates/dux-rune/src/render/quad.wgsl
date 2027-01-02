// Quads under any affine transform: what Rune's own pipeline doesn't draw.
// Colours are premultiplied sRGB and blend as they are, as in Qt Quick.

// `offset`: how far glyphs on whole pixels are from where their buffer has them.
struct Globals { viewport: vec2<f32>, offset: vec2<f32> }
// `m`, `t.xy`: device to local. `t.z`: the clip around this one, 0 for none.
struct Clip { m: vec4<f32>, t: vec4<f32>, rect: vec4<f32>, radii: vec4<f32> }

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> clips: array<Clip>;
@group(0) @binding(2) var<storage, read> paints: array<vec4<f32>>;
@group(0) @binding(3) var masks: texture_2d<f32>;
@group(0) @binding(4) var glyphs: texture_2d<f32>;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;
@group(1) @binding(2) var chroma: texture_2d<f32>;

const RECT: u32 = 0u;
const SHADOW: u32 = 1u;
const IMAGE: u32 = 2u;
const MASK: u32 = 3u;
const VIDEO: u32 = 4u;
// 5 is for `hdr.wgsl`.
const VIDEO_TEN: u32 = 6u;
const LINE: u32 = 7u;

struct In {
    @location(0) m: vec4<f32>,
    @location(1) rect: vec4<f32>,
    @location(2) radii: vec4<f32>,
    @location(3) fill: vec4<f32>,
    @location(4) border: vec4<f32>,
    @location(5) uv: vec4<f32>,
    // Translation, border width, shadow sigma. For a video the last two and the border bring its planes to RGB.
    @location(6) params: vec4<f32>,
    @location(7) clip: vec4<f32>,
    // Kind, paint, clip node, antialiased.
    @location(8) refs: vec4<u32>,
}

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) inv: vec4<f32>,
    @location(3) @interpolate(flat) rect: vec4<f32>,
    @location(4) @interpolate(flat) radii: vec4<f32>,
    @location(5) @interpolate(flat) fill: vec4<f32>,
    @location(6) @interpolate(flat) border: vec4<f32>,
    @location(7) @interpolate(flat) params: vec4<f32>,
    @location(8) @interpolate(flat) clip: vec4<f32>,
    @location(9) @interpolate(flat) refs: vec4<u32>,
}

@vertex
fn vs(@builtin(vertex_index) i: u32, q: In) -> Out {
    let c = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    let det = q.m.x * q.m.w - q.m.y * q.m.z;
    let inv = vec4<f32>(q.m.w, -q.m.y, -q.m.z, q.m.x) / det;
    var o: Out;
    var dev: vec2<f32>;
    if q.refs.x == MASK {
        dev = mix(q.rect.xy, q.rect.zw, c);
        let d = dev - q.params.xy;
        o.local = vec2<f32>(inv.x * d.x + inv.z * d.y, inv.y * d.x + inv.w * d.y);
        o.uv = q.uv.xy;
    } else {
        // A pixel more on each side for the soft edge.
        var grow = vec2<f32>(length(inv.xz), length(inv.yw)) * f32(q.refs.w);
        if q.refs.x == SHADOW { grow += vec2<f32>(q.params.w * 3.0); }
        let p = mix(q.rect.xy - grow, q.rect.zw + grow, c);
        dev = vec2<f32>(q.m.x * p.x + q.m.z * p.y, q.m.y * p.x + q.m.w * p.y) + q.params.xy;
        o.local = p;
        if q.m.y == 0.0 && q.m.z == 0.0 {
            dev = clamp(dev, q.clip.xy, q.clip.zw);
            o.local = (dev - q.params.xy) * inv.xw;
        }
        o.uv = mix(q.uv.xy, q.uv.zw, (o.local - q.rect.xy) / (q.rect.zw - q.rect.xy));
    }
    o.pos = vec4<f32>(dev.x / globals.viewport.x * 2.0 - 1.0, 1.0 - dev.y / globals.viewport.y * 2.0, 0.0, 1.0);
    o.inv = inv;
    o.rect = q.rect;
    o.radii = q.radii;
    o.fill = q.fill;
    o.border = q.border;
    o.params = q.params;
    o.clip = q.clip;
    o.refs = q.refs;
    return o;
}

fn corner(p: vec2<f32>, r: vec4<f32>) -> f32 {
    let side = select(r.wx, r.zy, p.x > 0.0);
    return select(side.y, side.x, p.y > 0.0);
}

// Coverage of the pixel around `p` by a rounded box. `inv` maps device to local.
fn cover(p: vec2<f32>, rect: vec4<f32>, radii: vec4<f32>, inv: vec4<f32>, soft: bool) -> f32 {
    if rect.z <= rect.x || rect.w <= rect.y { return 0.0; }
    let half = (rect.zw - rect.xy) * 0.5;
    let c = p - (rect.xy + rect.zw) * 0.5;
    let r = corner(c, radii);
    let q = abs(c) - half + r;
    if !soft {
        // Edges own their first pixel centre, as the rasterizer has it.
        let e = 0.001;
        if p.x < rect.x - e || p.y < rect.y - e || p.x >= rect.z - e || p.y >= rect.w - e { return 0.0; }
        return select(1.0, 0.0, q.x > 0.0 && q.y > 0.0 && dot(q, q) > r * r);
    }
    let k = 1.0 / vec2<f32>(length(inv.xz), length(inv.yw));
    let lim = vec2<f32>(0.5);
    let span = clamp((c + half) * k, -lim, lim) + clamp((half - c) * k, -lim, lim);
    let box = max(span.x, 0.0) * max(span.y, 0.0);
    if r <= 0.0 || q.x <= 0.0 || q.y <= 0.0 { return box; }
    let len = length(q);
    let n = q / len * sign(c);
    let slope = length(vec2<f32>(inv.x * n.x + inv.y * n.y, inv.z * n.x + inv.w * n.y));
    return min(box, clamp(0.5 - (len - r) / slope, 0.0, 1.0));
}

// How much of a pixel lies inside of a straight edge that is `d` from its middle and runs across `n`.
fn inside(d: f32, n: vec2<f32>) -> f32 {
    let a = max(abs(n.x), abs(n.y));
    let b = min(abs(n.x), abs(n.y));
    // Up to here the edge cuts two opposite sides of the pixel, and then a corner off.
    if abs(d) <= (a - b) * 0.5 { return 0.5 + d / a; }
    let left = max((a + b) * 0.5 - abs(d), 0.0);
    let corner = left * left / max(2.0 * a * b, 1e-9);
    return select(corner, 1.0 - corner, d > 0.0);
}

// As `cover`, but as exact as the rasterizer is, for a line under any transform. Its ends are square or half a circle.
fn line(p: vec2<f32>, rect: vec4<f32>, r: f32, inv: vec4<f32>) -> f32 {
    let half = (rect.zw - rect.xy) * 0.5;
    let c = p - (rect.xy + rect.zw) * 0.5;
    let across = 1.0 / vec2<f32>(length(inv.xz), length(inv.yw));
    let x = inv.xz * across.x;
    let y = inv.yw * across.y;
    let side = inside((half.y - c.y) * across.y, y) + inside((half.y + c.y) * across.y, y) - 1.0;
    let past = vec2<f32>(abs(c.x) - half.x + r, c.y);
    if r > 0.0 && past.x > 0.0 {
        let len = length(past);
        let n = past / len * vec2<f32>(sign(c.x), 1.0);
        // The circle bends away from the edge that touches it.
        return inside((r - len) * across.y - 1.0 / (24.0 * r * across.y), x * n.x + y * n.y);
    }
    return side * (inside((half.x - c.x) * across.x, x) + inside((half.x + c.x) * across.x, x) - 1.0);
}

fn erf2(x: vec2<f32>) -> vec2<f32> {
    let s = sign(x);
    let a = abs(x);
    var r = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    r *= r;
    return s - s / (r * r);
}

// A gaussian over a rounded box: exact across, sampled down.
fn shadow(p: vec2<f32>, rect: vec4<f32>, radii: vec4<f32>, sigma: f32) -> f32 {
    let half = (rect.zw - rect.xy) * 0.5;
    let c = p - (rect.xy + rect.zw) * 0.5;
    let lo = max(c.y - half.y, -3.0 * sigma);
    let hi = min(c.y + half.y, 3.0 * sigma);
    if hi <= lo { return 0.0; }
    let step = (hi - lo) / 12.0;
    var sum = 0.0;
    var y = lo + step * 0.5;
    for (var i = 0u; i < 12u; i++) {
        let cy = c.y - y;
        let rs = select(radii.xy, radii.wz, cy > 0.0);
        let d = max(vec2<f32>(0.0), abs(cy) - half.y + rs);
        let x = half.x - rs + sqrt(max(vec2<f32>(0.0), rs * rs - d * d));
        let e = erf2(vec2<f32>(c.x + x.x, c.x - x.y) * (0.70710678 / sigma));
        sum += exp(-y * y / (2.0 * sigma * sigma)) * (e.x - e.y) * 0.5;
        y += step;
    }
    return clamp(sum * step / (sigma * 2.50662827), 0.0, 1.0);
}

fn spread(t: f32, mode: f32) -> f32 {
    if mode == 1.0 { return fract(t); }
    if mode == 2.0 { return 1.0 - abs(fract(t * 0.5) * 2.0 - 1.0); }
    return clamp(t, 0.0, 1.0);
}

fn paint(at: u32, p: vec2<f32>) -> vec4<f32> {
    let head = paints[at];
    let g = paints[at + 1u];
    let f = paints[at + 2u];
    var t = 0.0;
    if head.x == 1.0 {
        let v = g.zw - g.xy;
        let l = dot(v, v);
        if l > 0.0 { t = dot(p - g.xy, v) / l; }
    } else if head.x == 2.0 {
        // The outermost of the circles from the focal one to the end one that passes through `p`.
        let pd = p - f.xy;
        let cd = g.xy - f.xy;
        let dr = g.z - g.w;
        let a = dot(cd, cd) - dr * dr;
        let b = dot(pd, cd) + g.w * dr;
        let c = dot(pd, pd) - g.w * g.w;
        if abs(a) < 0.00001 {
            if b == 0.0 { return vec4<f32>(0.0); }
            t = c / (2.0 * b);
        } else {
            let disc = b * b - a * c;
            if disc < 0.0 { return vec4<f32>(0.0); }
            let s = sqrt(disc);
            let hi = max((b + s) / a, (b - s) / a);
            let lo = min((b + s) / a, (b - s) / a);
            t = select(lo, hi, g.w + hi * dr >= 0.0);
        }
        if g.w + t * dr < 0.0 { return vec4<f32>(0.0); }
    } else {
        let d = p - g.xy;
        t = fract((atan2(-d.y, d.x) - g.z) / 6.28318531);
    }
    t = spread(t, head.y);
    let n = u32(head.z);
    var prev = paints[at + 3u].x;
    var color = paints[at + 4u];
    for (var i = 1u; i < n; i++) {
        let o = paints[at + 3u + i * 2u].x;
        let c = paints[at + 4u + i * 2u];
        if t >= o { color = c; prev = o; continue; }
        if t > prev { color = mix(color, c, (t - prev) / (o - prev)); }
        break;
    }
    return color * head.w;
}

// An upright image without soft edges, that no rounded clip touches: its box is all of it.
@fragment
fn fs_plain(in: Out) -> @location(0) vec4<f32> {
    return textureSample(image, image_sampler, in.uv) * in.fill;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    // Derivatives need uniform control flow, so this comes ahead of every branch.
    let texel = textureSample(image, image_sampler, in.uv);
    let dev = in.pos.xy;
    if dev.x < in.clip.x || dev.y < in.clip.y || dev.x >= in.clip.z || dev.y >= in.clip.w { return vec4<f32>(0.0); }
    let soft = in.refs.w != 0u;
    let kind = in.refs.x;
    var fill = in.fill;
    if in.refs.y != 0u { fill = paint(in.refs.y, in.local); }
    var color = vec4<f32>(0.0);
    if kind == RECT {
        let outer = cover(in.local, in.rect, in.radii, in.inv, soft);
        let bw = in.params.z;
        if bw > 0.0 {
            let inner = vec4<f32>(in.rect.xy + bw, in.rect.zw - bw);
            let ci = min(outer, cover(in.local, inner, max(in.radii - bw, vec4<f32>(0.0)), in.inv, soft));
            color = fill * ci + in.border * (outer - ci);
        } else {
            color = fill * outer;
        }
    } else if kind == LINE {
        color = fill * line(in.local, in.rect, in.radii.x, in.inv);
    } else if kind == SHADOW {
        color = fill * shadow(in.local, in.rect, in.radii, in.params.w);
    } else if kind == IMAGE {
        color = texel * fill * cover(in.local, in.rect, in.radii, in.inv, soft);
    } else if kind == VIDEO || kind == VIDEO_TEN {
        let grey = select(128.0 / 255.0, 32768.0 / 65535.0, kind == VIDEO_TEN);
        let y = (texel.r - in.params.z) * in.params.w;
        // Its derivatives are of no use: it has no smaller levels.
        let c = textureSampleLevel(chroma, image_sampler, in.uv, 0.0).rg - grey;
        let rgb = y + vec3<f32>(in.border.x * c.y, in.border.y * c.x + in.border.z * c.y, in.border.w * c.x);
        color = vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0) * fill;
        color *= cover(in.local, in.rect, in.radii, in.inv, soft);
    } else {
        color = fill * textureLoad(masks, vec2<i32>(floor(dev) + in.uv), 0).r;
    }
    return color * clipped(dev, in.refs.z);
}

// How much of a pixel the clips from `first` outwards leave.
fn clipped(dev: vec2<f32>, first: u32) -> f32 {
    var left = 1.0;
    var node = first;
    while node != 0u {
        let c = clips[node];
        let p = vec2<f32>(c.m.x * dev.x + c.m.z * dev.y, c.m.y * dev.x + c.m.w * dev.y) + c.t.xy;
        left *= cover(p, c.rect, c.radii, c.m, true);
        node = u32(c.t.z);
    }
    return left;
}
