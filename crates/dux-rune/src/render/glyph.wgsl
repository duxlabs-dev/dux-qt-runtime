// Appended to `quad.wgsl`: glyphs on whole pixels, those of a page of Rune's atlas.

struct Letter {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) fill: vec4<f32>,
    @location(1) @interpolate(flat) uv: vec2<i32>,
    @location(2) @interpolate(flat) node: u32,
}

@vertex
fn glyph(
    @builtin(vertex_index) i: u32,
    @location(0) rect: vec4<i32>,
    @location(1) fill: vec4<f32>,
    @location(2) uv: vec2<i32>,
    @location(3) node: u32,
) -> Letter {
    let corner = vec2<f32>(select(rect.xy, rect.zw, vec2<bool>((i & 1u) != 0u, (i >> 1u) != 0u)));
    let dev = corner + globals.offset;
    let at = vec4<f32>(dev.x / globals.viewport.x * 2.0 - 1.0, 1.0 - dev.y / globals.viewport.y * 2.0, 0.0, 1.0);
    // The paints tell how those that are stretched lie, and those stay where they are.
    return Letter(at, fill, uv - vec2<i32>(globals.offset), node);
}

// `node`: the clip node, the exponent of the coverage in steps of 1/8192 (0 for none), and whether it is stretched.
const NODE: u32 = 0xffffu;
const STRETCHED: u32 = 0x80000000u;

// `box`: a glyph's left top and size in the texture, with nothing around it.
fn texel(atlas: texture_2d<f32>, p: vec2<i32>, box: vec4<i32>) -> vec4<f32> {
    if any(p < vec2<i32>(0)) || any(p >= box.zw) { return vec4<f32>(0.0); }
    return textureLoad(atlas, box.xy + p, 0);
}

fn stretched(atlas: texture_2d<f32>, dev: vec2<f32>, uv: vec2<i32>) -> vec4<f32> {
    let at = u32(uv.x & 0xffff) | (u32(uv.y) << 16u);
    let place = paints[at];
    let box = vec4<i32>(paints[at + 1u]);
    let p = (dev - place.xy) * place.z - 0.5;
    let f = fract(p);
    let i = vec2<i32>(floor(p));
    let above = mix(texel(atlas, i, box), texel(atlas, i + vec2<i32>(1, 0), box), f.x);
    let below = mix(texel(atlas, i + vec2<i32>(0, 1), box), texel(atlas, i + vec2<i32>(1, 1), box), f.x);
    return mix(above, below, f.y);
}

@fragment
fn grey(in: Letter) -> @location(0) vec4<f32> {
    var c: f32;
    if (in.node & STRETCHED) != 0u {
        c = stretched(image, in.pos.xy, in.uv).r;
    } else {
        c = textureLoad(image, vec2<i32>(in.pos.xy) + in.uv, 0).r;
    }
    let exponent = (in.node >> 16u) & 0x7fffu;
    if exponent != 0u { c = pow(c, f32(exponent) / 8192.0); }
    return in.fill * (c * clipped(in.pos.xy, in.node & NODE));
}
