// Boxes of one colour on whole pixels.

// `offset`: how far what is drawn is from where its buffer has it.
struct Globals { viewport: vec2<f32>, offset: vec2<f32> }

@group(0) @binding(0) var<uniform> globals: Globals;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) color: vec4<f32>,
}

@vertex
fn vs(@builtin(vertex_index) i: u32, @location(0) rect: vec4<i32>, @location(1) color: vec4<f32>) -> Out {
    let c = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    let p = mix(vec2<f32>(rect.xy), vec2<f32>(rect.zw), c) + globals.offset;
    let at = vec4<f32>(p.x / globals.viewport.x * 2.0 - 1.0, 1.0 - p.y / globals.viewport.y * 2.0, 0.0, 1.0);
    return Out(at, color);
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    // The position is never negative. Without a use of it Mesa shades four pixels at once on AMD, and a Radeon 890M then
    // gives some along the edges of what is drawn the wrong colour.
    return in.color + min(in.pos.x, 0.0);
}
