// Appended to `glyph.wgsl`: glyphs whose colour channels have a coverage each, from a texture of our own.

struct Fringed {
    @location(0) @blend_src(0) color: vec4<f32>,
    @location(0) @blend_src(1) cover: vec4<f32>,
}

@fragment
fn fringed(in: Letter) -> Fringed {
    var o: Fringed;
    var c: vec4<f32>;
    if (in.node & STRETCHED) != 0u {
        c = stretched(glyphs, in.pos.xy, in.uv);
    } else {
        c = textureLoad(glyphs, vec2<i32>(in.pos.xy) + in.uv, 0);
    }
    c *= clipped(in.pos.xy, in.node & NODE);
    o.color = in.fill * c;
    o.cover = in.fill.a * c;
    return o;
}
