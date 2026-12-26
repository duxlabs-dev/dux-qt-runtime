//! `ShaderCmd` and `EffectCmd` against what Qt 6 draws on Metal at scale 1, and external textures.

mod common;

use std::rc::Rc;

use common::*;
use dux_rune::Offscreen;
use dux_rune::render::ExternalFrame;
use dux_scene::*;

fn texture(id: u64, size: f64, cmds: Vec<Cmd>) -> Cmd {
    Cmd::from(TextureDef {
        id: TextureId(id),
        list: Rc::new(DisplayList { cmds }),
        source_rect: Rect::new(0.0, 0.0, size, size),
        size: None,
        mipmap: false,
        samples: 1,
        revision: 1,
    })
}

fn of(id: u64) -> TextureSource {
    TextureSource::Texture(TextureId(id))
}

fn effect(id: u64, rect: Rect) -> EffectCmd {
    EffectCmd::new(of(id), rect)
}

fn program(fragment: &str, uniform_size: u32, samplers: &[&str]) -> Rc<ShaderProgram> {
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    let samplers = samplers.iter().enumerate().map(|(i, n)| SamplerBinding {
        name: n.to_string(),
        texture: i as u32 + 1,
        sampler: i as u32 + 501,
    });
    Rc::new(ShaderProgram {
        hash: BuildHasherDefault::<DefaultHasher>::default().hash_one(fragment),
        vertex: None,
        fragment: fragment.into(),
        uniform_binding: 0,
        uniform_size,
        matrix_offset: (uniform_size > 0).then_some(0),
        opacity_offset: (uniform_size > 0).then_some(64),
        samplers: samplers.collect(),
    })
}

fn shader(program: Rc<ShaderProgram>, rect: Rect, uniforms: Vec<u8>, textures: &[TextureSource]) -> ShaderCmd {
    let textures = textures.iter().map(|t| (t.clone(), Sampling::default())).collect();
    ShaderCmd { program, rect, uniforms, textures, blend: true, mesh: (1, 1) }
}

const UV: &str = "
struct U { m: mat4x4<f32>, opacity: f32, k: f32 }
@group(0) @binding(0) var<uniform> u: U;
@fragment fn main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(uv, u.k, 1.0) * u.opacity;
}";

fn uv(rect: Rect, k: f32) -> ShaderCmd {
    let mut uniforms = vec![0; 80];
    uniforms[68..72].copy_from_slice(&k.to_le_bytes());
    shader(program(UV, 80, &[]), rect, uniforms, &[])
}

#[test]
fn shaders_get_their_uniforms_and_place() {
    let _one = lock();
    let r = Rect::new(0.0, 0.0, 20.0, 20.0);
    let s = shoot(
        (120.0, 40.0),
        1.0,
        vec![
            save(Affine::translate(4.0, 4.0), 1.0),
            Cmd::from(uv(r, 1.0)),
            Cmd::Restore,
            save(Affine::translate(30.0, 4.0), 0.5),
            Cmd::from(uv(r, 0.0)),
            Cmd::Restore,
            // A square clip cuts, a round one too.
            clip(60.0, 4.0, 10.0, 10.0, 0.0),
            Cmd::from(uv(Rect::new(55.0, 0.0, 40.0, 40.0), 1.0)),
            Cmd::PopClip,
            clip(80.0, 4.0, 32.0, 32.0, 16.0),
            Cmd::from(uv(Rect::new(80.0, 4.0, 32.0, 32.0), 1.0)),
            Cmd::PopClip,
        ],
    );
    let texel = |x: f64, y: f64, b: u32| ((x * 255.0) as u32) << 16 | ((y * 255.0) as u32) << 8 | b;
    s.is(4, 4, texel(0.025, 0.025, 255), 1);
    s.is(23, 8, texel(0.975, 0.225, 255), 1);
    s.is(24, 8, 0, 0);
    s.is(40, 14, texel(0.2625, 0.2625, 0), 1);
    for (x, y, inside) in [(59, 8, false), (60, 4, true), (69, 13, true), (70, 8, false), (62, 14, false)] {
        assert_eq!(s.at(x, y)[2] == 255, inside, "{x},{y}");
    }
    s.is(81, 5, 0, 0);
    s.is(110, 34, 0, 0);
    s.is(96, 20, texel(0.516, 0.516, 255), 1);
    s.is(111, 20, texel(0.984, 0.516, 255), 12);
}

#[test]
fn a_vertex_shader_moves_a_mesh() {
    let _one = lock();
    let vertex = "
struct U { m: mat4x4<f32>, opacity: f32 }
@group(0) @binding(0) var<uniform> u: U;
struct Out { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn main(@location(0) pos: vec4<f32>, @location(1) uv: vec2<f32>) -> Out {
    // Down in the middle, where only a subdivided mesh has a vertex.
    let lift = select(0.0, 10.0, abs(uv.x - 0.5) < 0.01);
    return Out(u.m * vec4<f32>(pos.x, pos.y + lift, pos.zw), uv);
}";
    let base = program(UV, 80, &[]);
    let program = Rc::new(ShaderProgram {
        hash: 77,
        vertex: Some(vertex.into()),
        fragment: base.fragment.clone(),
        samplers: Vec::new(),
        ..*base
    });
    let cmd = |mesh| ShaderCmd { mesh, program: program.clone(), ..uv(Rect::new(0.0, 0.0, 20.0, 10.0), 1.0) };
    let s = shoot(
        (60.0, 30.0),
        1.0,
        vec![Cmd::from(cmd((1, 1))), save(Affine::translate(30.0, 0.0), 1.0), Cmd::from(cmd((2, 1))), Cmd::Restore],
    );
    let lit = |x, y| s.at(x, y)[2] == 255;
    assert!(lit(10, 1) && !lit(10, 15));
    assert!(!lit(40, 5) && lit(40, 15) && lit(31, 5));
}

#[test]
fn a_shader_that_does_not_compile_says_so() {
    let _one = lock();
    let bad = program("@fragment fn main() -> @location(0) vec4<f32> { return nothing; }", 0, &[]);
    let cmds = vec![Cmd::from(shader(bad, Rect::new(0.0, 0.0, 9.0, 9.0), Vec::new(), &[]))];
    let e = try_shoot((10.0, 10.0), cmds).unwrap_err();
    assert!(e.contains("doesn't compile"), "{e}");
}

#[test]
fn shaders_can_be_made_ahead_on_other_threads() {
    let _one = lock();
    let gpu = Offscreen::default();
    let area = Rect::new(0.0, 0.0, 9.0, 9.0);
    let draw = |cmd: ShaderCmd| {
        let list = Rc::new(DisplayList { cmds: vec![Cmd::from(cmd)] });
        gpu.render(&Frame { list, size: Size::new(10.0, 10.0), clear: Color::TRANSPARENT }, 1.0)
    };
    let maker = gpu.shaders();
    let bad = program("@fragment fn main() -> @location(0) vec4<f32> { return missing; }", 0, &[]);
    // There is no GPU yet, and nothing to do.
    maker.make(&bad);
    let plain = draw(uv(area, 0.5)).unwrap();
    let good = |n: usize| program(&UV.replace("u.k", &format!("(u.k + {n}.0 * 0.0)")), 80, &[]);
    let made: [_; 4] = std::array::from_fn(good);
    std::thread::scope(|s| {
        for _ in 0..3 {
            for p in made.iter().chain([&bad]) {
                let (maker, p) = (maker.clone(), (**p).clone());
                s.spawn(move || maker.make(&p));
            }
        }
    });
    for program in made {
        assert_eq!(draw(ShaderCmd { program, ..uv(area, 0.5) }).unwrap().rgba, plain.rgba);
    }
    let e = draw(shader(bad, area, Vec::new(), &[])).unwrap_err();
    assert!(e.contains("doesn't compile"), "{e}");
    gpu.cool_down();
    maker.make(&good(9));
}

/// The picture of `data/shaders.py`.
fn picture() -> Cmd {
    texture(
        1,
        32.0,
        vec![
            Cmd::from(rect(0.0, 0.0, 32.0, 32.0, 0xff4080c0)),
            Cmd::from(rect(0.0, 0.0, 16.0, 16.0, 0xffff8040)),
            Cmd::from(rect(16.0, 16.0, 16.0, 16.0, 0xffffffff)),
            Cmd::from(rect(10.0, 4.0, 4.0, 24.0, 0xff20c040)),
        ],
    )
}

/// The calendar's own shaders. They aren't in this repository: `DUX_QSB_REF` names the folder that has dux-calendar.
#[test]
fn the_calendars_shaders_match_qt() {
    let Some(dir) = std::env::var_os("DUX_QSB_REF") else {
        eprintln!("Skipping the calendar's shaders (set DUX_QSB_REF)");
        return;
    };
    let dir = std::path::Path::new(&dir).join("dux-calendar/dux-qml-common/DCommon/Shaders/qsb");
    let _one = lock();
    let mut wrong = Vec::new();
    for line in include_str!("data/shaders.txt").lines() {
        let [name, values, want] = line.split(' ').collect::<Vec<_>>()[..] else { panic!("{line}") };
        let qsb = std::fs::read(dir.join(format!("{name}.frag.qsb"))).unwrap();
        let program = dux_qsb::load(None, Some(&qsb)).unwrap();
        let mut block = vec![0; program.uniform_size as usize];
        let layout = dux_qsb::uniforms(None, Some(&qsb)).unwrap();
        for v in values.split(';') {
            let (key, v) = v.split_once('=').unwrap();
            let at = layout.iter().find(|u| u.name == key).unwrap_or_else(|| panic!("{name} has no {key}")).offset;
            for (i, v) in v.split(',').enumerate() {
                let at = at as usize + i * 4;
                block[at..at + 4].copy_from_slice(&v.parse::<f32>().unwrap().to_le_bytes());
            }
        }
        let textures = vec![of(1); program.samplers.len()];
        let cmd = shader(Rc::new(program), Rect::new(0.0, 0.0, 96.0, 96.0), block, &textures);
        let s = shoot((96.0, 96.0), 1.0, vec![picture(), Cmd::from(cmd)]);
        let mut worst = (0, 0, 0);
        for (i, px) in want.as_bytes().chunks(6).enumerate() {
            let (x, y) = (i as u32 % 16 * 6 + 3, i as u32 / 16 * 6 + 3);
            let want = u32::from_str_radix(std::str::from_utf8(px).unwrap(), 16).unwrap().to_be_bytes();
            let off = s.at(x, y).iter().zip(&want[1..]).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            worst = worst.max((off, x, y));
        }
        if worst.0 > 2 {
            wrong.push((name, worst));
        }
    }
    assert!(wrong.is_empty(), "off by, at: {wrong:?}");
}

#[test]
fn effects_adjust_colours_as_qt() {
    let _one = lock();
    let colors = [0xffff8040, 0xff4080c0, 0x80ff8040, 0xff808080];
    let blue = hex(0xff2060e0);
    let r = Rect::new(0.0, 0.0, 8.0, 8.0);
    let e = |id| effect(id, r);
    type Case = (fn(&mut EffectCmd, Color), [u32; 4]);
    let cases: [Case; 5] = [
        (|_, _| {}, [0xff8040, 0x4080c0, 0x804020, 0x808080]),
        (|e, _| e.contrast = 0.5, [0xff8020, 0x2080e0, 0xa04010, 0x808080]),
        (|e, _| e.saturation = -0.5, [0xcf8f6f, 0x5a7a9a, 0x684838, 0x808080]),
        (
            |e, c| (e.colorization, e.colorization_color) = (0.5, c.with_opacity(128.0 / 255.0)),
            [0xc46f53, 0x346ba9, 0x623729, 0x646c7c],
        ),
        (
            |e, c| {
                (e.brightness, e.contrast, e.saturation) = (0.3, 0.4, -0.5);
                (e.colorization, e.colorization_color) = (0.5, c);
            },
            [0xe3c6cf, 0x81a3d1, 0x726368, 0xa0adc6],
        ),
    ];
    let mut cmds: Vec<_> =
        (0..4).map(|i| texture(i, 8.0, vec![Cmd::from(rect(0.0, 0.0, 8.0, 8.0, colors[i as usize]))])).collect();
    for (row, case) in cases.iter().enumerate() {
        for i in 0..4 {
            let mut e = e(i);
            case.0(&mut e, blue);
            cmds.extend([save(Affine::translate(i as f64 * 10.0, row as f64 * 10.0), 1.0), Cmd::from(e), Cmd::Restore]);
        }
    }
    let s = shoot((40.0, 50.0), 1.0, cmds);
    for (row, (_, want)) in cases.iter().enumerate() {
        for (i, want) in want.iter().enumerate() {
            s.is(i as u32 * 10 + 4, row as u32 * 10 + 4, *want, 2);
        }
    }
}

#[test]
fn masks_fade_as_qt() {
    let _one = lock();
    let ramp: Vec<u8> = (0..=255u8).flat_map(|a| [a; 4]).collect();
    let ramp = TextureSource::Pixels(Rc::new(Pixels { width: 256, height: 1, rgba: ramp.into() }));
    // Low threshold and spread, high ones, inverted; then every 32nd pixel from 16 on.
    type Case = ((f32, f32), (f32, f32), bool, [u32; 8]);
    let cases: [Case; 5] = [
        ((0.5, 1.0), (0.0, 0.0), false, [0, 0, 0, 0, 255, 255, 255, 255]),
        ((0.5, 1.0), (1.0, 0.0), false, [3, 24, 60, 104, 152, 197, 232, 252]),
        ((0.0, 0.5), (0.0, 0.5), false, [255, 255, 244, 173, 79, 10, 0, 0]),
        ((0.25, 0.75), (0.5, 0.5), false, [81, 175, 244, 255, 255, 243, 172, 78]),
        ((0.5, 1.0), (1.0, 0.0), true, [252, 231, 195, 151, 103, 58, 23, 3]),
    ];
    let mut cmds = vec![texture(1, 256.0, vec![Cmd::from(rect(0.0, 0.0, 256.0, 256.0, 0xffffffff))])];
    for (i, (threshold, spread, inverted, _)) in cases.iter().enumerate() {
        let mask = EffectMask { source: ramp.clone(), inverted: *inverted, threshold: *threshold, spread: *spread };
        let rect = Rect::new(0.0, i as f64 * 8.0, 256.0, 8.0);
        cmds.push(Cmd::from(EffectCmd { mask: Some(mask), ..effect(1, rect) }));
    }
    let s = shoot((256.0, 40.0), 1.0, cmds);
    for (i, case) in cases.iter().enumerate() {
        for (k, want) in case.3.iter().enumerate() {
            s.is(16 + 32 * k as u32, i as u32 * 8 + 4, want * 0x010101, 3);
        }
    }
}

/// A white box from x = 64 on: every fourth pixel.
#[test]
fn blurs_have_qts_profile() {
    let _one = lock();
    let want: [(f64, [u32; 33]); 3] = [
        (
            16.0,
            [
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 3, 10, 31, 163, 231, 247, 253, 254, 255, 255, 255, 255, 255,
                255, 255, 255, 255, 255, 255, 255,
            ],
        ),
        (
            32.0,
            [
                0, 0, 0, 0, 1, 1, 1, 2, 3, 4, 5, 9, 15, 22, 39, 70, 137, 195, 221, 236, 242, 247, 250, 251, 252, 253,
                254, 254, 254, 255, 255, 255, 255,
            ],
        ),
        (
            64.0,
            [
                4, 4, 4, 4, 5, 9, 12, 16, 21, 25, 31, 41, 52, 66, 84, 106, 131, 155, 176, 194, 205, 216, 226, 231, 235,
                240, 245, 248, 249, 250, 251, 252, 253,
            ],
        ),
    ];
    for (blur, want) in want {
        let mut cmds = vec![texture(1, 400.0, vec![Cmd::from(rect(0.0, 0.0, 400.0, 400.0, 0xffffffff))])];
        cmds.push(Cmd::from(EffectCmd { blur, ..effect(1, Rect::new(64.0, -200.0, 400.0, 400.0)) }));
        let s = shoot((140.0, 8.0), 1.0, cmds);
        println!("{blur}: {:?}", (0..33).map(|i| s.at(i * 4, 4)[0]).collect::<Vec<_>>());
        for (i, want) in want.iter().enumerate() {
            s.is(i as u32 * 4, 4, want * 0x010101, 4);
        }
    }
}

#[test]
fn shadows_lie_under_as_in_qt() {
    let _one = lock();
    let shadow = |blur, x, y, scale, opacity| {
        // The colour's alpha counts for nothing.
        Some(EffectShadow { color: hex(0x8000ff00), opacity, blur, offset: Point::new(x, y), scale })
    };
    let mut cmds = vec![texture(1, 30.0, vec![Cmd::from(rect(0.0, 0.0, 30.0, 30.0, 0xffff0000))])];
    let mut add = |x: f64, e: &dyn Fn(&mut EffectCmd)| {
        let mut cmd = effect(1, Rect::new(x, 20.0, 30.0, 30.0));
        e(&mut cmd);
        cmds.push(Cmd::from(cmd));
    };
    add(20.0, &|e| e.shadow = shadow(0.0, 10.0, 5.0, 1.0, 0.5));
    add(80.0, &|e| e.shadow = shadow(0.0, 10.0, 0.0, 1.2, 1.0));
    add(220.0, &|e| {
        e.shadow = shadow(0.0, 10.0, 0.0, 1.0, 1.0);
        (e.brightness, e.colorization, e.colorization_color) = (0.5, 1.0, hex(0xff0000ff));
    });
    add(290.0, &|e| e.shadow = shadow(16.0, 0.0, 0.0, 1.0, 1.0));
    add(360.0, &|e| {
        e.shadow = shadow(8.0, 15.0, 0.0, 1.0, 1.0);
        e.blur = 16.0;
    });
    let s = shoot((430.0, 70.0), 1.0, cmds);
    // The first four are exact: x, y, colour.
    for (x, y, want) in [
        (49, 21, 0xff0000),
        (50, 21, 0),
        (50, 35, 0x008000),
        (59, 35, 0x008000),
        (60, 35, 0),
        (30, 52, 0x008000),
        (29, 52, 0),
        (122, 35, 0x00ea00),
        (123, 35, 0x001500),
        (230, 35, 0x0000cc),
        (255, 35, 0x00ff00),
        (260, 35, 0),
    ] {
        s.is(x, y, want, 3);
    }
    for (x, y, want) in [
        (289, 35, 0x005d00),
        (285, 35, 0x001800),
        (278, 35, 0x000300),
        (305, 52, 0x003000),
        (375, 35, 0xf90100),
        (390, 35, 0x22a200),
        (398, 35, 0x00f300),
        (405, 35, 0x014500),
        (359, 35, 0x5d0000),
    ] {
        s.is(x, y, want, 6);
    }
}

#[test]
fn a_shadow_shows_through_as_in_qt() {
    let _one = lock();
    let shadow =
        EffectShadow { color: hex(0xff00ff00), opacity: 0.5, blur: 0.0, offset: Point::new(15.0, 0.0), scale: 1.0 };
    let s = shoot(
        (60.0, 10.0),
        1.0,
        vec![
            Cmd::from(rect(0.0, 0.0, 60.0, 10.0, 0xffffffff)),
            texture(1, 30.0, vec![Cmd::from(rect(0.0, 0.0, 30.0, 30.0, 0x80ff0000))]),
            Cmd::from(EffectCmd { shadow: Some(shadow), ..effect(1, Rect::new(5.0, 0.0, 30.0, 30.0)) }),
        ],
    );
    for (x, want) in [(10, 0xff7f7f), (25, 0xdf9f7f), (40, 0xbfffbf), (55, 0xffffff)] {
        s.is(x, 5, want, 1);
    }
}

#[test]
fn a_blur_at_scale_two_looks_the_same() {
    let _one = lock();
    let cmds = || {
        let e = EffectCmd { blur: 20.0, ..effect(1, Rect::new(30.0, 30.0, 40.0, 40.0)) };
        vec![texture(1, 40.0, vec![Cmd::from(rect(0.0, 0.0, 40.0, 40.0, 0xffffffff))]), Cmd::from(e)]
    };
    let (one, two) = (shoot((100.0, 100.0), 1.0, cmds()), shoot((100.0, 100.0), 2.0, cmds()));
    for x in 0..100 {
        // Between the two device pixels.
        let b = (u16::from(two.at(x * 2, 100)[0]) + u16::from(two.at(x * 2 + 1, 100)[0])) / 2;
        assert!(u16::from(one.at(x, 50)[0]).abs_diff(b) <= 8, "{x}: {} {b}", one.at(x, 50)[0]);
    }
}

#[test]
fn a_blur_that_repeats_the_edge_keeps_its_colour() {
    let _one = lock();
    let halves =
        vec![Cmd::from(rect(0.0, 0.0, 50.0, 100.0, 0xffff0000)), Cmd::from(rect(50.0, 0.0, 50.0, 100.0, 0xff0000ff))];
    let e = EffectCmd { blur: 32.0, repeats_edge: true, ..effect(1, Rect::new(10.0, 10.0, 100.0, 100.0)) };
    let s = shoot((120.0, 120.0), 1.0, vec![texture(1, 100.0, halves), Cmd::from(e)]);
    for (x, y) in [(10, 10), (10, 60), (14, 109)] {
        s.is(x, y, 0xff0000, 2);
        s.is(119 - x, y, 0x0000ff, 2);
    }
    s.is(9, 60, 0, 0);
    s.is(110, 60, 0, 0);
    let middle = s.at(60, 60);
    assert!(middle[0] > 90 && middle[2] > 90, "{middle:?}");
}

#[test]
fn effects_follow_clips_opacity_and_new_content() {
    let _one = lock();
    let off = dux_rune::Offscreen::default();
    let frame = |color: u32, revision| {
        let Cmd::Texture(def) = texture(1, 20.0, vec![Cmd::from(rect(0.0, 0.0, 20.0, 20.0, color))]) else {
            unreachable!()
        };
        let e = || Cmd::from(EffectCmd { blur: 8.0, ..effect(1, Rect::new(0.0, 0.0, 20.0, 20.0)) });
        let cmds = vec![
            Cmd::from(TextureDef { revision, ..*def }),
            save(Affine::translate(20.0, 20.0), 0.5),
            e(),
            Cmd::Restore,
            save(Affine::translate(70.0, 20.0), 1.0),
            clip(0.0, 0.0, 20.0, 20.0, 10.0),
            e(),
            Cmd::PopClip,
            Cmd::Restore,
        ];
        Frame { list: Rc::new(DisplayList { cmds }), size: Size::new(120.0, 60.0), clear: Color::BLACK }
    };
    for (color, revision, channel) in [(0xffff0000, 1, 0), (0xff00ff00, 2, 1), (0xff00ff00, 2, 1)] {
        let s = Shot(off.render(&frame(color, revision), 1.0).unwrap());
        assert!(s.at(30, 30)[channel].abs_diff(127) < 6, "{:?}", s.at(30, 30));
        assert!(s.at(18, 30)[channel] > 10);
        assert!(s.at(80, 30)[channel] > 240);
        assert_eq!((s.at(68, 30)[channel], s.at(71, 21)[channel]), (0, 0));
    }
}

#[test]
fn external_frames_change_without_a_list() {
    let _one = lock();
    let off = dux_rune::Offscreen::default();
    let image = ImageCmd {
        source: TextureSource::External(7),
        src: Rect::new(0.0, 0.0, 1.0, 1.0),
        dst: Rect::new(0.0, 0.0, 10.0, 10.0),
        radii: [0.0; 4],
        sampling: Sampling::default(),
        tint: Color::WHITE,
    };
    let list = Rc::new(DisplayList { cmds: vec![Cmd::from(image)] });
    let frame = Frame { list, size: Size::new(10.0, 10.0), clear: Color::BLACK };
    let of = |px: [u8; 4]| ExternalFrame::Pixels(Rc::new(Pixels { width: 1, height: 1, rgba: px.to_vec().into() }));
    for (px, want) in [([255, 0, 0, 255], 0xff0000), ([0, 0, 255, 255], 0x0000ff)] {
        off.set_external(7, Some(of(px))).unwrap();
        Shot(off.render(&frame, 1.0).unwrap()).is(5, 5, want, 0);
    }
    off.set_external(7, None).unwrap();
    assert!(off.render(&frame, 1.0).unwrap_err().contains("texture 7"));
}
