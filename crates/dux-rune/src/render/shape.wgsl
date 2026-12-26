// Shadows, pictures, lines, triangles, and boxes and glyphs that a rounded or soft clip touches, from Rune's instances. Ported from Rune's shaders (MIT), which draw
// the same with everything else in them: a driver takes 40 ms and 6 to 10 MB for each cut of those.

struct Globals { viewport: vec2<f32>, pad: vec2<f32>, flags: vec4<f32> }

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var images: texture_2d<f32>;
@group(0) @binding(3) var<uniform> projection: vec4<f32>;
@group(0) @binding(4) var image_sampler: sampler;
// The same bytes, not taken for sRGB.
@group(0) @binding(6) var images_plain: texture_2d<f32>;

struct In {
    @location(0) rect: vec4<f32>,
    @location(1) radii: vec4<f32>,
    @location(2) fill: vec4<f32>,
    @location(3) border: vec4<f32>,
    // Border width, kind, sigma, and the opacity from which on a border hides the fill.
    @location(4) params: vec4<f32>,
    // Of a picture: where it is in the atlas, and its size there. Of a triangle: its last corner.
    @location(5) uv: vec4<f32>,
    @location(6) clip: vec4<f32>,
    // How far the clip is soft inside each edge, how much of that has passed already, and its radii.
    @location(7) fade: vec4<u32>,
}

struct Out {
    @builtin(position) pos: vec4<f32>,
    // The middle, and from there to the corner.
    @location(0) @interpolate(flat) at: vec4<f32>,
    @location(1) @interpolate(flat) radii: vec4<f32>,
    @location(2) @interpolate(flat) fill: vec4<f32>,
    @location(3) @interpolate(flat) border: vec4<f32>,
    @location(4) @interpolate(flat) params: vec4<f32>,
    @location(5) @interpolate(flat) clip: vec4<f32>,
    @location(6) @interpolate(flat) round: vec4<f32>,
    @location(7) @interpolate(flat) uv: vec4<f32>,
    @location(8) @interpolate(flat) soft: vec4<f32>,
    @location(9) @interpolate(flat) passed: u32,
}

// One radius, or four in seven bits each.
fn unpack(w: u32) -> vec4<f32> {
    if w == 0u || (w & 0x60000000u) != 0x60000000u { return vec4<f32>(bitcast<f32>(w)); }
    let step = select(0.5, 2.0, (w & 0x10000000u) != 0u);
    return vec4<f32>((vec4<u32>(w) >> vec4<u32>(0u, 7u, 14u, 21u)) & vec4<u32>(0x7fu)) * step;
}

// A number of 16 bits. The least of them aren't told from nothing.
fn wide(bits: u32) -> f32 {
    let size = bits & 0x7fffu;
    if size < 0x400u { return 0.0; }
    return bitcast<f32>(((bits & 0x8000u) << 16u) | ((size << 13u) + 0x38000000u));
}

const GLYPH: f32 = 2.0;
const LINE: f32 = 5.0;
const TRIANGLE: f32 = 6.0;

fn least(v: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(min(v.x, v.y));
}

// A corner of the box along a triangle's longest edge, a pixel wider all around. An upright box around a slanted
// sliver is mostly empty. `at` where that is no smaller.
fn along(a: vec2<f32>, b: vec2<f32>, c: vec2<f32>, corner: vec2<f32>, at: vec2<f32>, upright: vec2<f32>) -> vec2<f32> {
    let ab = length(b - a);
    let bc = length(c - b);
    let ca = length(a - c);
    var o = array<vec2<f32>, 3>(a, b, c);
    if bc >= ab && bc >= ca {
        o = array<vec2<f32>, 3>(b, c, a);
    } else if ca >= ab {
        o = array<vec2<f32>, 3>(c, a, b);
    }
    let size = max(max(ab, bc), ca);
    let dir = (o[1] - o[0]) / max(size, 1e-6);
    let across = vec2<f32>(-dir.y, dir.x);
    let h = dot(o[2] - o[0], across);
    if size <= 1e-6 || (size + 2.0) * (abs(h) + 2.0) >= upright.x * upright.y { return at; }
    let to = mix(vec2<f32>(-1.0, min(h, 0.0) - 1.0), vec2<f32>(size, max(h, 0.0)) + 1.0, corner);
    return o[0] + dir * to.x + across * to.y;
}

@vertex
fn vs(@builtin(vertex_index) n: u32, i: In) -> Out {
    // Only a shadow has its sigma there, and glyphs have no soft edges of their own.
    let grow = select(select(i.params.z * 3.0, 0.0, i.params.y > 1.5) + 1.0, 0.0, i.params.y == GLYPH);
    let lo = max(i.rect.xy - grow, i.clip.xy - 1.0);
    let hi = max(min(i.rect.xy + i.rect.zw + grow, i.clip.zw + 1.0), lo);
    let corner = vec2<f32>(f32(n & 1u), f32(n >> 1u));
    var dev = select(lo, hi, corner > vec2<f32>(0.5));
    if i.params.y == TRIANGLE { dev = along(i.radii.xy, i.radii.zw, i.uv.xy, corner, dev, hi - lo); }
    dev -= projection.xy;
    let size = select(g.viewport, projection.zw, projection.z > 0.0);
    let half = i.rect.zw * 0.5;
    var o: Out;
    o.pos = vec4<f32>(dev.x / size.x * 2.0 - 1.0, 1.0 - dev.y / size.y * 2.0, 0.0, 1.0);
    o.at = vec4<f32>(i.rect.xy + half, half);
    // Of lines and triangles, two points.
    o.radii = select(min(i.radii, least(half)), i.radii, i.params.y == LINE || i.params.y == TRIANGLE);
    o.fill = i.fill;
    o.border = i.border;
    o.params = i.params;
    o.clip = i.clip;
    o.uv = i.uv;
    o.soft = vec4<f32>(wide(i.fade.x), wide(i.fade.x >> 16u), wide(i.fade.y), wide(i.fade.y >> 16u));
    o.passed = i.fade.z;
    o.round = min(unpack(i.fade.w), least((i.clip.zw - i.clip.xy) * 0.5));
    return o;
}

// From a pixel to the edge of a rounded box, less than nothing inside.
fn distance_to(p: vec2<f32>, half: vec2<f32>, radii: vec4<f32>) -> f32 {
    let side = select(radii.xw, radii.yz, p.x > 0.0);
    let r = select(side.x, side.y, p.y > 0.0);
    let q = abs(p) - half + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - r;
}

// From nothing at the edge to all of it, `width` pixels in. One less than nothing rises evenly.
fn ramp(d: f32, width: f32) -> f32 {
    if width == 0.0 { return clamp(d + 0.5, 0.0, 1.0); }
    let x = clamp(d / abs(width), 0.0, 1.0);
    return select(x * x * (3.0 - 2.0 * x), x, width < 0.0);
}

// How much of a pixel its clip leaves.
fn left(p: vec2<f32>, i: Out) -> f32 {
    let c = i.clip;
    if c.z <= c.x || c.w <= c.y { return 0.0; }
    let within = vec4<f32>(p - c.xy, c.zw - p);
    let hard = clamp(within + 0.5, vec4<f32>(0.0), vec4<f32>(1.0));
    var straight = hard.x * hard.y * hard.z * hard.w;
    if any(i.soft != vec4<f32>(0.0)) {
        straight = 1.0;
        for (var e = 0u; e < 4u; e++) {
            let passed = f32((i.passed >> (e * 8u)) & 0x7fu) / 127.0;
            let width = select(i.soft[e], 0.0, passed == 1.0);
            let soft = ramp(within[e] + passed * abs(width), width);
            straight *= select(soft, min(soft, hard[e]), passed > 0.0);
        }
    }
    if all(i.round == vec4<f32>(0.0)) { return straight; }
    let half = (c.zw - c.xy) * 0.5;
    return straight * clamp(0.5 - distance_to(p - c.xy - half, half, i.round), 0.0, 1.0);
}

@fragment
fn clipped(i: Out) -> @location(0) vec4<f32> {
    let p = i.pos.xy + projection.xy;
    let d = distance_to(p - i.at.xy, i.at.zw, i.radii);
    let outer = clamp(0.5 - d, 0.0, 1.0);
    let width = i.params.x;
    var color = i.fill * outer;
    if width > 0.0 {
        let ring = outer - clamp(0.5 - d - width, 0.0, 1.0);
        let hide = clamp(i.border.a / max(i.params.w, 1e-6), 0.0, 1.0);
        // The fill ends below the border, not along its soft outer edge.
        let under = select(0.0, width * 0.5, hide > 0.999 && any(i.radii != vec4<f32>(0.0)));
        color = i.border * ring + i.fill * (clamp(0.5 - d - under, 0.0, 1.0) * (1.0 - hide * ring));
    }
    return color * left(p, i);
}

fn erf2(x: vec2<f32>) -> vec2<f32> {
    let s = sign(x);
    let a = abs(x);
    var r = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    r = r * r;
    return s - s / (r * r);
}

fn row(x: f32, y: f32, sigma: f32, radii: vec4<f32>, half: vec2<f32>) -> f32 {
    let r = select(radii.xy, radii.wz, y > 0.0);
    let delta = min(vec2<f32>(half.y) - r - vec2<f32>(abs(y)), vec2<f32>(0.0));
    let curved = vec2<f32>(half.x) - r + sqrt(max(vec2<f32>(0.0), r * r - delta * delta));
    let integral = 0.5 + 0.5 * erf2((x + vec2<f32>(-curved.y, curved.x)) * (sqrt(0.5) / sigma));
    return integral.y - integral.x;
}

// After Evan Wallace's shadows of rounded boxes: exact along x, four samples along y.
@fragment
fn shadow(i: Out) -> @location(0) vec4<f32> {
    let dev = i.pos.xy + projection.xy;
    let color = i.fill * left(dev, i);
    let p = dev - i.at.xy;
    let half = i.at.zw;
    let sigma = max(i.params.z, 0.01);
    let most = max(max(i.radii.x, i.radii.y), max(i.radii.z, i.radii.w));
    // As much as the samples below come to where no edge is near.
    if abs(p.x) <= half.x - 6.0 * sigma && abs(p.y) <= half.y - most - 6.0 * sigma { return color * 0.99863125; }
    let start = clamp(-3.0 * sigma, p.y - half.y, p.y + half.y);
    let end = clamp(3.0 * sigma, p.y - half.y, p.y + half.y);
    let step = (end - start) / 4.0;
    var y = start + step * 0.5;
    var sum = 0.0;
    for (var n = 0; n < 4; n++) {
        let weight = exp(-(y * y) / (2.0 * sigma * sigma)) / (sqrt(2.0 * 3.14159265) * sigma);
        sum += row(p.x, p.y - y, sigma, i.radii, half) * weight * step;
        y += step;
    }
    return color * sum;
}

fn encode(x: vec3<f32>) -> vec3<f32> {
    let v = clamp(x, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(1.055 * pow(v, vec3<f32>(1.0 / 2.4)) - 0.055, v * 12.92, v <= vec3<f32>(0.0031308));
}

const PREMULTIPLIED: u32 = 1u;
const TINTED: u32 = 2u;
const DISPLAY_P3: u32 = 8u;
const OPAQUE: u32 = 128u;

// Premultiplied, for sums of sRGB's own values.
fn texel(t: vec2<i32>, flags: u32) -> vec4<f32> {
    let straight = (flags & PREMULTIPLIED) == 0u;
    let wide = (flags & DISPLAY_P3) != 0u;
    if !wide && has_plain() {
        let e = textureLoad(images_plain, t, 0);
        if straight { return vec4<f32>(e.rgb * e.a, e.a); }
        if e.a <= 0.0 || e.a >= 1.0 { return e * ceil(e.a); }
    }
    let c = textureLoad(images, t, 0);
    if c.a <= 0.0 { return vec4<f32>(0.0); }
    var linear = c.rgb / select(c.a, 1.0, straight);
    if wide {
        linear = vec3<f32>(
            dot(linear, vec3<f32>(1.2249402, -0.2249402, 0.0)),
            dot(linear, vec3<f32>(-0.0420570, 1.0420570, 0.0)),
            dot(linear, vec3<f32>(-0.0196376, -0.0786361, 1.0982737)),
        );
    }
    return vec4<f32>(encode(linear) * c.a, c.a);
}

fn has_plain() -> bool {
    return g.pad.x > 0.5;
}

@fragment
fn picture(i: Out) -> @location(0) vec4<f32> {
    let p = i.pos.xy + projection.xy;
    let cover = clamp(0.5 - distance_to(p - i.at.xy, i.at.zw, i.radii), 0.0, 1.0) * left(p, i);
    if cover <= 0.0 { return vec4<f32>(0.0); }
    let flags = u32(i.params.z + 0.5);
    let lo = vec2<i32>(i.uv.xy);
    let hi = max(lo + vec2<i32>(i.uv.zw) - 1, lo);
    let at = (p - i.at.xy + i.at.zw) * i.uv.zw / (i.at.zw * 2.0);
    if (flags & (OPAQUE | DISPLAY_P3)) == OPAQUE && has_plain() {
        // Its texels sum up as they are.
        let inside = clamp(vec2<f32>(lo) + at, vec2<f32>(lo) + 0.5, vec2<f32>(hi) + 0.5);
        let uv = inside / vec2<f32>(textureDimensions(images_plain));
        return textureSampleLevel(images_plain, image_sampler, uv, 0.0) * (i.fill.a * cover);
    }
    let first = floor(at - 0.5);
    let f = at - 0.5 - first;
    let a = clamp(lo + vec2<i32>(first), lo, hi);
    let b = clamp(lo + vec2<i32>(first) + 1, lo, hi);
    let above = mix(texel(a, flags), texel(vec2<i32>(b.x, a.y), flags), f.x);
    let below = mix(texel(vec2<i32>(a.x, b.y), flags), texel(b, flags), f.x);
    let color = mix(above, below, f.y);
    if (flags & TINTED) != 0u { return i.fill * (color.a * cover); }
    return color * (i.fill.a * cover);
}

// Thinner than a pixel, it is a paler one a pixel wide.
fn line(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, half: f32, is_round: bool) -> f32 {
    let w = max(half, 0.5);
    let size = length(b - a);
    var d = length(p - a) - w;
    if size < 1e-4 {
        if !is_round { return 0.0; }
    } else {
        let dir = (b - a) / size;
        let along = dot(p - a, dir);
        if is_round {
            d = length(p - a - dir * clamp(along, 0.0, size)) - w;
        } else {
            let across = abs(dir.x * (p.y - a.y) - dir.y * (p.x - a.x));
            let q = vec2<f32>(abs(along - size * 0.5) - size * 0.5, across - w);
            d = min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0)));
        }
    }
    return clamp(0.5 - d, 0.0, 1.0) * min(half * 2.0, 1.0);
}

// Whether the triangle to c's side of a-b has the pixel. The ends are put in one order, so that of two triangles with
// that edge exactly one has it.
fn owns(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> bool {
    let swap = a.x > b.x || (a.x == b.x && a.y > b.y);
    let lo = select(a, b, swap);
    let e = select(b, a, swap) - lo;
    let side = e.x * (c.y - lo.y) - e.y * (c.x - lo.x);
    let v = e.x * (p.y - lo.y) - e.y * (p.x - lo.x);
    return select(v < 0.0, v >= 0.0, side > 0.0);
}

// What an edge of the triangle leaves of the pixel. Only an outer one is soft, and not past its ends: a neighbour has
// the pixels there.
fn beside(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>, is_outer: bool) -> f32 {
    if !is_outer { return select(0.0, 1.0, owns(p, a, b, c)); }
    let e = b - a;
    let n = vec2<f32>(-e.y, e.x) / max(length(e), 1e-6);
    let d = dot(p - a, n) * select(-1.0, 1.0, dot(c - a, n) >= 0.0);
    let t = dot(p - a, e) / max(dot(e, e), 1e-6);
    if t < 0.0 || t > 1.0 { return select(0.0, 1.0, d >= 0.0); }
    return clamp(d + 0.5, 0.0, 1.0);
}

@fragment
fn stroke(i: Out) -> @location(0) vec4<f32> {
    let p = i.pos.xy + projection.xy;
    let a = i.radii.xy;
    let b = i.radii.zw;
    var cover: f32;
    if i.params.y == LINE {
        cover = line(p, a, b, i.params.x, i.params.z > 0.5);
    } else {
        let c = i.uv.xy;
        let outer = u32(i.params.x + 0.5);
        cover = beside(p, a, b, c, (outer & 1u) != 0u) * beside(p, b, c, a, (outer & 2u) != 0u)
            * beside(p, c, a, b, (outer & 4u) != 0u);
    }
    return i.fill * cover * left(p, i);
}

// One on whole pixels.
@fragment
fn glyph(i: Out) -> @location(0) vec4<f32> {
    let p = i.pos.xy + projection.xy;
    let cover = textureLoad(atlas, vec2<i32>(i.uv.xy + floor(p - i.at.xy + i.at.zw)), 0).r;
    return i.fill * (pow(cover, i.params.w) * left(p, i));
}
