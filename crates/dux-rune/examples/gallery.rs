//! Draws every kind of command into a PNG: `gallery out.png [scale]`.

use std::f64::consts::PI;
use std::rc::Rc;

use dux_rune::Offscreen;
use dux_scene::*;

#[path = "../tests/common/mod.rs"]
mod common;
use common::{hex, rect};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let out = args.next().unwrap_or_else(|| "gallery.png".into());
    let scale = args.next().map_or(Ok(2.0), |s| s.parse()).map_err(|e| format!("scale: {e}"))?;
    let draw = Offscreen::default();
    let frame = Frame {
        list: Rc::new(DisplayList { cmds: cells(&*draw.text()) }),
        size: Size::new(COLUMNS as f64 * CELL, 6.0 * CELL),
        clear: hex(0xff1e1e2e),
    };
    let t = std::time::Instant::now();
    let px = draw.render(&frame, scale)?;
    let first = t.elapsed();
    let t = std::time::Instant::now();
    draw.render(&frame, scale)?;
    println!("{}: first frame {first:.1?}, second {:.1?}", draw.info(), t.elapsed());
    std::fs::write(&out, png(&px)).map_err(|e| format!("{out}: {e}"))
}

const CELL: f64 = 120.0;
const COLUMNS: usize = 6;

fn cells(text: &dyn TextEngine) -> Vec<Cmd> {
    let cells: Vec<Vec<Cmd>> = vec![
        borders(),
        corners(),
        linear(),
        many_stops(),
        radial(),
        conical(),
        shadow(0.0),
        shadow(20.0),
        turned_rects(),
        skewed(),
        rounded_clip(),
        nested_clips(),
        image(false),
        image(true),
        tiled(),
        turned_image(),
        strokes(),
        dashes(),
        star(FillRule::OddEven),
        star(FillRule::NonZero),
        curves(),
        texture(),
        opacity(),
        hairlines(),
        words(text, Affine::IDENTITY),
        words(text, turn(-20.0)),
        thin(),
        mipmap(),
        shader(false),
        shader(true),
        effect(5, |e| e.blur = 12.0),
        effect(6, |e| {
            e.shadow = Some(EffectShadow {
                color: Color::BLACK,
                opacity: 0.8,
                blur: 16.0,
                offset: Point::new(6.0, 10.0),
                scale: 1.0,
            });
        }),
        effect(7, |e| (e.colorization, e.colorization_color) = (1.0, hex(0xff89b4fa))),
        effect(8, |e| {
            let ramp = (0..64u8).flat_map(|i| [i * 4; 4]).collect();
            e.mask = Some(EffectMask {
                source: TextureSource::Pixels(Rc::new(Pixels { width: 64, height: 1, rgba: ramp })),
                inverted: false,
                threshold: (0.5, 1.0),
                spread: (1.0, 0.0),
            });
        }),
    ];
    let mut out = Vec::new();
    for (i, cell) in cells.into_iter().enumerate() {
        let at = Affine::translate((i % COLUMNS) as f64 * CELL, (i / COLUMNS) as f64 * CELL);
        out.push(Cmd::Save { transform: at, opacity: 1.0 });
        out.push(Cmd::PushClip(Clip { rect: Rect::new(4.0, 4.0, CELL - 8.0, CELL - 8.0), radii: [0.0; 4] }));
        out.push(Cmd::from(rect(4.0, 4.0, CELL - 8.0, CELL - 8.0, 0xff313244)));
        out.extend(cell);
        out.extend([Cmd::PopClip, Cmd::Restore]);
    }
    out
}

fn round(x: f64, y: f64, w: f64, h: f64, r: f64, color: u32) -> RectCmd {
    RectCmd { radii: [r; 4], antialias: true, ..rect(x, y, w, h, color) }
}

fn turn(degrees: f64) -> Affine {
    let c = CELL / 2.0;
    Affine::translate(c, c).then_inner(Affine::rotate(degrees)).then_inner(Affine::translate(-c, -c))
}

fn under(m: Affine, cmds: Vec<Cmd>) -> Vec<Cmd> {
    let mut out = vec![Cmd::Save { transform: m, opacity: 1.0 }];
    out.extend(cmds);
    out.push(Cmd::Restore);
    out
}

fn rainbow() -> Stops {
    let colors = [0xfff38ba8, 0xfffab387, 0xfff9e2af, 0xffa6e3a1, 0xff89b4fa, 0xffcba6f7];
    Stops(colors.iter().enumerate().map(|(i, c)| (i as f32 / 5.0, hex(*c))).collect())
}

fn borders() -> Vec<Cmd> {
    let b = |w, c, r| RectCmd { border: w, border_color: hex(c), ..r };
    vec![
        Cmd::from(b(1.0, 0xffcdd6f4, rect(14.0, 14.0, 40.0, 40.0, 0xff45475a))),
        Cmd::from(b(4.0, 0xffcba6f7, round(66.0, 14.0, 40.0, 40.0, 10.0, 0xff45475a))),
        Cmd::from(b(6.0, 0x80f38ba8, round(14.0, 66.0, 40.0, 40.0, 14.0, 0xffa6e3a1))),
        Cmd::from(b(2.0, 0xff89b4fa, round(66.0, 66.0, 40.0, 40.0, 20.0, 0x00000000))),
    ]
}

fn corners() -> Vec<Cmd> {
    let radii = [4.0, 30.0, 0.0, 16.0];
    vec![Cmd::from(RectCmd {
        radii,
        border: 3.0,
        border_color: hex(0xfff9e2af),
        ..round(20.0, 20.0, 80.0, 80.0, 0.0, 0xff585b70)
    })]
}

fn linear() -> Vec<Cmd> {
    let v = Paint::Linear {
        from: Point::new(20.0, 20.0),
        to: Point::new(20.0, 100.0),
        stops: Stops(vec![(0.0, hex(0xff89b4fa)), (1.0, hex(0x00f38ba8))]),
        spread: Spread::Pad,
    };
    vec![Cmd::from(RectCmd { fill: v, ..round(20.0, 20.0, 80.0, 80.0, 12.0, 0) })]
}

fn many_stops() -> Vec<Cmd> {
    let band = |y, spread, to| {
        let fill = Paint::Linear { from: Point::new(14.0, y), to: Point::new(to, y), stops: rainbow(), spread };
        Cmd::from(RectCmd { fill, ..rect(14.0, y, 92.0, 26.0, 0) })
    };
    vec![band(14.0, Spread::Pad, 106.0), band(47.0, Spread::Repeat, 44.0), band(80.0, Spread::Reflect, 44.0)]
}

fn radial() -> Vec<Cmd> {
    let fill = Paint::Radial {
        center: Point::new(60.0, 60.0),
        radius: 44.0,
        focal: Point::new(45.0, 45.0),
        focal_radius: 4.0,
        stops: rainbow(),
        spread: Spread::Pad,
    };
    vec![Cmd::from(RectCmd { fill, ..round(16.0, 16.0, 88.0, 88.0, 44.0, 0) })]
}

fn conical() -> Vec<Cmd> {
    let fill = Paint::Conical { center: Point::new(60.0, 60.0), angle: 90.0, stops: rainbow() };
    vec![Cmd::from(RectCmd { fill, ..round(16.0, 16.0, 88.0, 88.0, 20.0, 0) })]
}

fn shadow(degrees: f64) -> Vec<Cmd> {
    let shadow = ShadowCmd {
        rect: Rect::new(30.0, 30.0, 60.0, 60.0),
        radii: [12.0; 4],
        color: hex(0xc0000000),
        offset: Point::new(0.0, 6.0),
        blur: 24.0,
        spread: 2.0,
    };
    under(turn(degrees), vec![Cmd::from(shadow), Cmd::from(round(30.0, 30.0, 60.0, 60.0, 12.0, 0xfff5c2e7))])
}

fn turned_rects() -> Vec<Cmd> {
    let one = |d, c| {
        let r = RectCmd { border: 2.0, border_color: hex(0xffcdd6f4), ..round(25.0, 25.0, 70.0, 70.0, 8.0, c) };
        under(turn(d), vec![Cmd::from(r)])
    };
    [one(45.0, 0xff89b4fa), one(20.0, 0x8089b4fa)].concat()
}

fn skewed() -> Vec<Cmd> {
    let m = Affine([1.0, 0.0, -0.5, 0.6, 40.0, 24.0]);
    under(
        m,
        vec![Cmd::from(RectCmd {
            border: 4.0,
            border_color: hex(0xffa6e3a1),
            ..round(10.0, 10.0, 70.0, 100.0, 16.0, 0xff585b70)
        })],
    )
}

fn rounded_clip() -> Vec<Cmd> {
    let mut out = vec![Cmd::PushClip(Clip { rect: Rect::new(20.0, 20.0, 80.0, 80.0), radii: [24.0, 0.0, 24.0, 0.0] })];
    out.push(Cmd::from(rect(0.0, 0.0, 120.0, 60.0, 0xfffab387)));
    out.push(Cmd::from(rect(0.0, 60.0, 120.0, 60.0, 0xff94e2d5)));
    out.push(Cmd::PopClip);
    out
}

fn nested_clips() -> Vec<Cmd> {
    let clip =
        |i: f64, r| Cmd::PushClip(Clip { rect: Rect::new(i, i, 120.0 - i * 2.0, 120.0 - i * 2.0), radii: [r; 4] });
    let mut out = vec![clip(14.0, 46.0), Cmd::from(rect(0.0, 0.0, 120.0, 120.0, 0xff45475a))];
    out.extend(under(
        turn(30.0),
        vec![
            clip(24.0, 12.0),
            Cmd::from(rect(0.0, 0.0, 120.0, 60.0, 0xfff38ba8)),
            Cmd::from(rect(0.0, 60.0, 120.0, 60.0, 0xff89b4fa)),
            Cmd::PopClip,
        ],
    ));
    out.push(Cmd::PopClip);
    out
}

fn checker(n: u32) -> Rc<Pixels> {
    let texel = |i: u32| match (i % n + i / n) % 2 {
        0 => [0xf3, 0x8b, 0xa8, 255],
        _ => [(i % n * 255 / n) as u8, (i / n * 255 / n) as u8, 0xfa, 255],
    };
    Rc::new(Pixels { width: n, height: n, rgba: (0..n * n).flat_map(texel).collect() })
}

fn picture(n: u32, dst: Rect, smooth: bool, r: f64) -> ImageCmd {
    ImageCmd {
        source: TextureSource::Pixels(checker(n)),
        src: Rect::new(0.0, 0.0, f64::from(n), f64::from(n)),
        dst,
        radii: [r; 4],
        sampling: Sampling { smooth, ..Default::default() },
        tint: Color::WHITE,
    }
}

fn image(smooth: bool) -> Vec<Cmd> {
    vec![Cmd::from(picture(6, Rect::new(20.0, 20.0, 80.0, 80.0), smooth, if smooth { 20.0 } else { 0.0 }))]
}

fn tiled() -> Vec<Cmd> {
    let i = picture(4, Rect::new(14.0, 14.0, 92.0, 92.0), false, 0.0);
    let sampling = Sampling { smooth: false, mipmap: false, wrap_x: Wrap::Repeat, wrap_y: Wrap::Mirror };
    vec![Cmd::from(ImageCmd { src: Rect::new(0.0, 0.0, 12.0, 12.0), sampling, tint: hex(0xc0ffffff), ..i })]
}

fn turned_image() -> Vec<Cmd> {
    under(turn(30.0), vec![Cmd::from(picture(8, Rect::new(28.0, 28.0, 64.0, 64.0), true, 8.0))])
}

fn path(els: Vec<PathEl>) -> Rc<Path> {
    Rc::new(Path(els))
}

fn stroke(width: f64, cap: Cap, join: Join) -> Stroke {
    Stroke { width, cap, join, miter_limit: 4.0, dash: Vec::new(), dash_offset: 0.0 }
}

fn strokes() -> Vec<Cmd> {
    let kinds = [(Cap::Flat, Join::Miter), (Cap::Square, Join::Bevel), (Cap::Round, Join::Round)];
    let one = |(i, (cap, join)): (usize, (Cap, Join))| {
        let y = 40.0 + i as f64 * 30.0;
        let p = [(24.0, y), (60.0, y - 20.0), (96.0, y)].map(|(x, y)| Point::new(x, y));
        Cmd::from(PathCmd {
            path: path(vec![PathEl::Move(p[0]), PathEl::Line(p[1]), PathEl::Line(p[2])]),
            fill: None,
            stroke: Some((Paint::Solid(hex(0xfff9e2af)), stroke(10.0, cap, join))),
            antialias: true,
        })
    };
    kinds.into_iter().enumerate().map(one).collect()
}

fn circle(cx: f64, cy: f64, r: f64) -> Rc<Path> {
    let k = r * 0.552_284_75;
    let p = |x: f64, y: f64| Point::new(cx + x, cy + y);
    path(vec![
        PathEl::Move(p(r, 0.0)),
        PathEl::Cubic(p(r, k), p(k, r), p(0.0, r)),
        PathEl::Cubic(p(-k, r), p(-r, k), p(-r, 0.0)),
        PathEl::Cubic(p(-r, -k), p(-k, -r), p(0.0, -r)),
        PathEl::Cubic(p(k, -r), p(r, -k), p(r, 0.0)),
        PathEl::Close,
    ])
}

fn dashes() -> Vec<Cmd> {
    let ring = |r, cap, dash: &[f64], color| {
        let s = Stroke { dash: dash.to_vec(), ..stroke(6.0, cap, Join::Round) };
        Cmd::from(PathCmd {
            path: circle(60.0, 60.0, r),
            fill: None,
            stroke: Some((Paint::Solid(hex(color)), s)),
            antialias: true,
        })
    };
    vec![ring(44.0, Cap::Flat, &[2.0, 1.0], 0xff89b4fa), ring(28.0, Cap::Round, &[0.0, 2.0], 0xffa6e3a1)]
}

fn star(rule: FillRule) -> Vec<Cmd> {
    let at = |i: usize| {
        let a = i as f64 * 0.8 * PI - PI / 2.0;
        Point::new(60.0 + 46.0 * a.cos(), 62.0 + 46.0 * a.sin())
    };
    let mut els = vec![PathEl::Move(at(0))];
    els.extend((1..5).map(|i| PathEl::Line(at(i))));
    els.push(PathEl::Close);
    let fill = Paint::Linear {
        from: Point::new(14.0, 0.0),
        to: Point::new(106.0, 0.0),
        stops: rainbow(),
        spread: Spread::Pad,
    };
    vec![Cmd::from(PathCmd { path: path(els), fill: Some((fill, rule)), stroke: None, antialias: true })]
}

fn curves() -> Vec<Cmd> {
    let p = Point::new;
    let els = vec![
        PathEl::Move(p(20.0, 90.0)),
        PathEl::Cubic(p(30.0, 0.0), p(60.0, 120.0), p(70.0, 40.0)),
        PathEl::Quad(p(100.0, 10.0), p(100.0, 90.0)),
        PathEl::Close,
    ];
    vec![Cmd::from(PathCmd {
        path: path(els),
        fill: Some((Paint::Solid(hex(0x6094e2d5)), FillRule::NonZero)),
        stroke: Some((Paint::Solid(hex(0xff94e2d5)), stroke(2.0, Cap::Flat, Join::Round))),
        antialias: true,
    })]
}

fn drawn(id: u64, list: Vec<Cmd>, dst: Rect, mipmap: bool) -> Vec<Cmd> {
    let source_rect = Rect::new(0.0, 0.0, CELL, CELL);
    let def = TextureDef {
        id: TextureId(id),
        list: Rc::new(DisplayList { cmds: list }),
        source_rect,
        size: Some((240, 240)),
        mipmap,
        samples: 0,
        revision: 1,
    };
    let image = ImageCmd {
        source: TextureSource::Texture(def.id),
        src: Rect::new(0.0, 0.0, 240.0, 240.0),
        dst,
        radii: [0.0; 4],
        sampling: Sampling { mipmap, ..Default::default() },
        tint: Color::WHITE,
    };
    vec![Cmd::from(def), Cmd::from(image)]
}

fn texture() -> Vec<Cmd> {
    // Two of the same list: one texture within another.
    let inner = drawn(1, [shadow(0.0), strokes()].concat(), Rect::new(0.0, 0.0, 120.0, 120.0), false);
    under(turn(10.0), drawn(2, inner, Rect::new(20.0, 20.0, 80.0, 80.0), false))
}

/// Rings around the middle, by a fragment shader.
fn shader(round: bool) -> Vec<Cmd> {
    let program = ShaderProgram {
        hash: 1,
        vertex: None,
        fragment: "
struct U { m: mat4x4<f32>, opacity: f32 }
@group(0) @binding(0) var<uniform> u: U;
@fragment fn main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let d = length(uv - 0.5) * 40.0;
    return vec4<f32>(uv, 0.8, 1.0) * (0.5 + 0.5 * cos(d)) * u.opacity;
}"
        .into(),
        uniform_binding: 0,
        uniform_size: 80,
        matrix_offset: Some(0),
        opacity_offset: Some(64),
        samplers: Vec::new(),
    };
    let rect = Rect::new(15.0, 15.0, 90.0, 90.0);
    let cmd = Cmd::from(ShaderCmd {
        program: Rc::new(program),
        rect,
        uniforms: vec![0; 80],
        textures: Vec::new(),
        blend: true,
        mesh: (1, 1),
    });
    if round {
        return vec![Cmd::PushClip(Clip { rect, radii: [30.0; 4] }), cmd, Cmd::PopClip];
    }
    under(turn(15.0), vec![cmd])
}

fn effect(id: u64, with: impl FnOnce(&mut EffectCmd)) -> Vec<Cmd> {
    let mut cmds = drawn(id, star(FillRule::NonZero), Rect::default(), false);
    cmds.pop();
    let mut e = EffectCmd::new(TextureSource::Texture(TextureId(id)), Rect::new(0.0, 0.0, CELL, CELL));
    with(&mut e);
    cmds.push(Cmd::from(e));
    cmds
}

fn mipmap() -> Vec<Cmd> {
    let lines = (0..60).map(|i| Cmd::from(rect(f64::from(i) * 2.0, 0.0, 1.0, 120.0, 0xffcdd6f4))).collect::<Vec<_>>();
    [
        drawn(3, lines.clone(), Rect::new(10.0, 10.0, 45.0, 100.0), true),
        drawn(4, lines, Rect::new(65.0, 10.0, 45.0, 100.0), false),
    ]
    .concat()
}

fn opacity() -> Vec<Cmd> {
    vec![
        Cmd::Save { transform: Affine::IDENTITY, opacity: 0.5 },
        Cmd::from(round(16.0, 16.0, 60.0, 60.0, 10.0, 0xfff38ba8)),
        Cmd::from(round(44.0, 44.0, 60.0, 60.0, 10.0, 0xff89b4fa)),
        Cmd::Restore,
    ]
}

fn hairlines() -> Vec<Cmd> {
    let mut out: Vec<Cmd> =
        (0..9).map(|i| Cmd::from(rect(12.0 + f64::from(i) * 12.0, 12.0, 1.0, 96.0, 0xffa6adc8))).collect();
    out.extend((0..9).map(|i| Cmd::from(rect(12.0, 12.0 + f64::from(i) * 12.0, 97.0, 0.5, 0xffa6adc8))));
    out
}

fn thin() -> Vec<Cmd> {
    let lines = (0..10).map(|i| {
        let y = 16.0 + f64::from(i) * 9.0;
        Cmd::from(RectCmd { antialias: true, ..rect(16.0, y, 88.0, 0.1 + f64::from(i) * 0.2, 0xffffffff) })
    });
    under(turn(7.0), lines.collect())
}

fn words(engine: &dyn TextEngine, m: Affine) -> Vec<Cmd> {
    let font = FontSpec { pixel_size: 18.0, ..Default::default() };
    let text = |s: &str, y, color| {
        Cmd::from(TextCmd {
            layout: engine.layout(&TextRequest::new(s, font.clone())),
            origin: Point::new(16.0, y),
            color: hex(color),
            style: TextStyleEffect::Normal,
            render: TextRender::Qt,
            selection: None,
        })
    };
    under(m, vec![text("Tuesday", 30.0, 0xffcdd6f4), text("28 Oct 9", 60.0, 0xffcba6f7)])
}

/// A PNG without compression, which needs no crate.
fn png(px: &Pixels) -> Vec<u8> {
    let crc = |parts: [&[u8]; 2]| {
        !parts.concat().iter().fold(!0u32, |c, b| {
            (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 })
        })
    };
    let mut raw = Vec::new();
    for row in px.rgba.chunks(px.width as usize * 4) {
        raw.push(0);
        // PNG wants straight alpha.
        raw.extend(row.as_chunks::<4>().0.iter().flat_map(|p| {
            let a = u32::from(p[3]).max(1);
            let c = |v: u8| (u32::from(v) * 255 / a).min(255) as u8;
            [c(p[0]), c(p[1]), c(p[2]), p[3]]
        }));
    }
    let (mut a, mut b) = (1u32, 0u32);
    for v in &raw {
        a = (a + u32::from(*v)) % 65521;
        b = (b + a) % 65521;
    }
    let mut z = vec![0x78, 1];
    let blocks = raw.chunks(65535).count();
    for (i, block) in raw.chunks(65535).enumerate() {
        let n = block.len() as u16;
        z.push(u8::from(i + 1 == blocks));
        z.extend(n.to_le_bytes());
        z.extend((!n).to_le_bytes());
        z.extend(block);
    }
    z.extend((b << 16 | a).to_be_bytes());

    let mut head = Vec::new();
    head.extend(px.width.to_be_bytes());
    head.extend(px.height.to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (name, data) in [(b"IHDR", &head[..]), (b"IDAT", &z), (b"IEND", &[])] {
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(name);
        out.extend(data);
        out.extend(crc([name, data]).to_be_bytes());
    }
    out
}
