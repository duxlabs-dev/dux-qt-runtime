//! Whatever is left out or cut to size, the pixels stay.

use std::rc::Rc;

use dux_scene::*;

use rune_render_core::offscreen::Offscreen;

use super::{ExternalFrame, Kept, Painter, Region, Warm};
use crate::gpu::{FORMAT, PATIENCE, finish};
use crate::text::RuneText;

pub(super) struct Dice(pub u32);

impl Dice {
    pub(super) fn below(&mut self, n: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 16) % n
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u32) as usize]
    }

    /// Often whole pixels.
    fn length(&mut self, most: u32) -> f64 {
        f64::from(self.below(most)) + self.one(&[0.0, 0.0, 0.0, 0.5, 0.3])
    }

    fn area(&mut self) -> Rect {
        let (x, y) = (self.length(180) - 20.0, self.length(140) - 20.0);
        let (w, h) = self.one(&[(200, 160), (200, 160), (60, 50), (12, 12)]);
        Rect::new(x, y, self.length(w) + 1.0, self.length(h) + 1.0)
    }

    fn color(&mut self) -> Color {
        let mut part = || self.below(256) as u8;
        let (r, g, b) = (part(), part(), part());
        Color::from_u8(r, g, b, self.one(&[255, 255, 255, 255, 120, 0]))
    }

    fn radii(&mut self) -> [f64; 4] {
        let r = self.one(&[0.0, 0.0, 6.0, 12.5]);
        if self.below(6) == 0 { [r, 0.0, 9.0, 3.0] } else { [r; 4] }
    }
}

/// A list of all kinds of things, `deep` levels of lists.
pub(super) fn list(d: &mut Dice, text: &RuneText, deep: u32) -> Rc<DisplayList> {
    let mut cmds = Vec::new();
    let (mut saves, mut clips) = (0, 0);
    for _ in 0..4 + d.below(8) {
        match d.below(16) {
            0..=5 => {
                let radii = d.radii();
                cmds.push(Cmd::from(RectCmd {
                    rect: d.area(),
                    radii,
                    fill: Paint::Solid(d.color()),
                    border: d.one(&[0.0, 0.0, 1.0, 1.5]),
                    border_color: d.color(),
                    antialias: radii != [0.0; 4] || d.below(4) == 0,
                }));
            }
            6 | 7 => cmds.push(Cmd::from(ShadowCmd {
                rect: d.area(),
                radii: d.radii(),
                color: Color::rgba(0.0, 0.1, 0.0, 0.6),
                offset: Point::new(d.length(6), 3.0),
                blur: d.length(24),
                spread: d.length(3),
            })),
            8 => {
                let (x, y) = (f64::from(4 * d.below(5)), f64::from(4 * d.below(5)));
                let transform = d.one(&[
                    Affine::translate(x, y),
                    Affine::translate(x, y),
                    Affine::scale(2.0, 2.0),
                    Affine::scale(-1.0, 1.0),
                    Affine::rotate(17.0),
                ]);
                cmds.push(Cmd::Save { transform, opacity: d.one(&[1.0, 1.0, 0.5]) });
                saves += 1;
            }
            9 => {
                // On whole pixels: Rune's rounded clip and ours differ a little elsewhere.
                let r = d.area();
                let [x, y, w, h] = [r.x, r.y, r.w + 4.0, r.h + 4.0].map(|v| (v / 4.0).floor() * 4.0);
                cmds.push(Cmd::PushClip(Clip { rect: Rect::new(x, y, w, h), radii: d.radii() }));
                clips += 1;
            }
            10 if clips > 0 => {
                cmds.push(Cmd::PopClip);
                clips -= 1;
            }
            11 if saves > 0 => {
                cmds.push(Cmd::Restore);
                saves -= 1;
            }
            12 => {
                let rgba = (0..8 * 8 * 4).map(|i| if i % 4 == 3 { 255 } else { (d.below(256)) as u8 }).collect();
                let dst = d.area();
                let radii = d.radii();
                let source = TextureSource::Pixels(Rc::new(Pixels { width: 8, height: 8, rgba }));
                let src = Rect::new(0.0, 0.0, 8.0, 8.0);
                let tint = Color::WHITE;
                cmds.push(Cmd::from(ImageCmd { source, src, dst, radii, sampling: Sampling::default(), tint }));
            }
            13 => {
                let font = FontSpec { pixel_size: d.one(&[11.0, 16.0]), ..Default::default() };
                let content = format!("Text {}", d.below(1000));
                cmds.push(Cmd::from(TextCmd {
                    layout: text.layout(&TextRequest::new(&*content, font)),
                    origin: Point::new(d.length(150), d.length(120)),
                    color: d.color(),
                    style: TextStyleEffect::Normal,
                    render: TextRender::Qt,
                    selection: None,
                }));
            }
            _ if deep > 0 => {
                let l = list(d, text, deep - 1);
                cmds.push(if d.below(4) == 0 { Cmd::Group(l) } else { Cmd::List(l) });
            }
            _ => {}
        }
    }
    Rc::new(DisplayList { cmds })
}

/// Text, boxes, lines and a shadow as a native view draws them, and the same left to Rune. `is_early`: only what is
/// drawn before all shaders are there.
#[cfg(feature = "native")]
fn piece(d: &mut Dice, text: &RuneText, is_cut: bool, is_early: bool) -> (Cmd, Cmd) {
    use rune_paint::{
        Instance, KIND_GRADIENT, KIND_RADIAL, KIND_RECT, KIND_SEGMENT, KIND_SHADOW, KIND_TRIANGLE, pack_fade,
    };

    let (x, y) = (f64::from(d.below(100)), f64::from(d.below(100)));
    let content = format!("Piece {}{}", d.below(1000), if is_early { "" } else { "\u{1f600}" });
    let cmd = TextCmd {
        layout: text.layout(&TextRequest::new(&*content, FontSpec { pixel_size: 13.0, ..Default::default() })),
        origin: Point::new(x + 4.0, y + 2.0),
        color: d.color(),
        style: TextStyleEffect::Normal,
        render: TextRender::Native,
        selection: None,
    };
    let all = [-1e6, -1e6, 1e6, 1e6];
    let clip = if is_cut { [x as f32, y as f32, x as f32 + 40.0, y as f32 + 11.0] } else { all };
    let color = |d: &mut Dice| super::flatten::premultiply(d.color(), 1.0);
    let card = Instance {
        rect: [x as f32, y as f32, 60.0, 20.0],
        radii: [d.one(&[0.0, 5.0]); 4],
        fill: color(d),
        params: [0.0, KIND_RECT, 0.0, 1.0],
        clip: all,
        ..bytemuck::Zeroable::zeroed()
    };
    let shadow = Instance {
        rect: [x as f32 + 2.0, y as f32 + 3.0, 56.0, 20.0],
        params: [0.0, KIND_SHADOW, d.one(&[1.0, 3.5]), 0.0],
        fill: color(d),
        clip: d.one(&[all, clip]),
        ..card
    };
    let mut badge =
        Instance { rect: [x as f32 + 30.0, y as f32 + 4.0, 30.0, 12.0], fill: color(d), border: color(d), ..card };
    (badge.params[0], badge.clip) = (d.one(&[0.0, 1.0, 2.0]), clip);
    // As a card cuts what is in it.
    if d.below(2) == 0 {
        badge.clip = [x as f32, y as f32, x as f32 + 60.0, y as f32 + 20.0];
        badge.round_clip_corners([d.one(&[2.0, 9.0]); 4]);
    }
    let mut instances = vec![shadow, card, badge];
    // A line, and a box of two triangles that share an edge.
    let corners = [[3.0, 6.0], [17.5, 4.0], [18.0, 13.0], [2.0, 15.5]].map(|[a, b]| [x as f32 + a, y as f32 + b]);
    let line = Instance {
        radii: [corners[0][0], corners[0][1], corners[2][0], corners[2][1]],
        params: [d.one(&[0.3, 1.0, 2.5]), KIND_SEGMENT, d.one(&[0.0, 1.0]), 1.0],
        rect: [x as f32 - 1.0, y as f32, 24.0, 20.0],
        fill: color(d),
        border: [0.0; 4],
        ..badge
    };
    let half = |[a, b, c]: [usize; 3], outer: f32| Instance {
        radii: [corners[a][0], corners[a][1], corners[b][0], corners[b][1]],
        uv: [corners[c][0], corners[c][1], 0.0, 0.0],
        params: [outer, KIND_TRIANGLE, 0.0, 1.0],
        fill: line.fill.map(|v| v * 0.5),
        ..line
    };
    if !is_early && d.below(2) == 0 {
        // And a slanted sliver, whose upright box is mostly empty.
        let [a, b, c] = [[2.0, 3.0], [57.0, 16.0], [55.0, 17.5]].map(|[a, b]| [x as f32 + a, y as f32 + b]);
        let sliver = Instance {
            rect: [a[0], a[1], b[0] - a[0], c[1] - a[1]],
            radii: [a[0], a[1], b[0], b[1]],
            uv: [c[0], c[1], 0.0, 0.0],
            ..half([0, 1, 2], 7.0)
        };
        instances.extend([half([0, 1, 2], 3.0), half([0, 2, 3], 6.0), line, sliver]);
    }
    let _ = text.emit(&cmd, Affine::IDENTITY, clip, 1.0, &mut instances);
    // As a list that fades out above and below, scrolled a little.
    if !is_early && d.below(3) == 0 {
        let within = [x as f32, y as f32 + 1.0, x as f32 + 60.0, y as f32 + 18.0];
        let passed = d.one(&[0.0, 2.0, 7.0]);
        let fade = pack_fade([0.0, 7.0, 0.0, -9.0], [0.0, -passed, 0.0, 0.0], [0.0; 4]);
        for i in &mut instances {
            i.clip = within;
            i.fade = fade;
        }
        (instances[0].clip, instances[0].fade) = (all, [0; 4]);
        let mut round = instances[1];
        round.round_clip_corners([6.0; 4]);
        (instances[1].fade, instances[2].fade) = (round.fade, fade);
    }
    // Colours along a line or around a circle, the way Rune has three of them, and the corner beside a bar.
    if d.below(2) == 0 {
        let [a, b, c] = [color(d), color(d), color(d)];
        let uv = d.one(&[[9.0, 7.0, 14.0, 14.0], [0.02, 0.03, 0.0, 0.0], [-0.04, 0.0, 0.0, 0.0]]);
        let part = |fill, border, from, to| Instance {
            rect: [x as f32 + 38.0, y as f32 + 2.0, 20.0, 16.0],
            fill,
            border,
            params: [from, KIND_RADIAL, 0.0, to],
            uv,
            ..badge
        };
        instances.extend([part(a, b, 0.1, 2.4), part(b, c, 2.4, 0.9)]);
        let own = Instance { rect: [x as f32 + 20.0, y as f32 + 2.0, 12.0, 12.0], radii: [0.0; 4], ..badge };
        let uv = d.one(&[[12.0; 4], [0.0, 12.0, 12.0, 12.0], [12.0, 0.0, 12.0, 8.0]]);
        let corner = Instance { uv, fill: [0.0; 4], border: a, ..own };
        instances.push(Instance { params: [2.99, KIND_RADIAL, 0.0, 1.0], ..corner });
        let down = Instance { rect: [x as f32 + 4.0, y as f32 + 3.0, 12.0, 14.0], uv: b, fill: a, ..badge };
        instances.push(Instance { params: [0.0, KIND_GRADIENT, 0.0, 1.0], ..down });
    }
    let residency = text.residency(|| {});
    residency.record(&instances, &[]);
    let area = Rect::new(x, y, 60.0, 20.0);
    super::flatten::ours_and_runes(area, &instances, &residency)
}

pub(super) fn frame(list: Rc<DisplayList>) -> Frame {
    Frame { list, size: Size::new(200.0, 160.0), clear: Color::rgba(0.2, 0.2, 0.3, 1.0) }
}

/// A box without a border or round corners.
fn filled(rect: Rect, color: Color, antialias: bool) -> RectCmd {
    let (radii, border_color) = ([0.0; 4], Color::TRANSPARENT);
    RectCmd { rect, radii, fill: Paint::Solid(color), border: 0.0, border_color, antialias }
}

/// All of a texture, as it is.
fn shown(id: TextureId, all: Rect) -> Cmd {
    let (source, sampling) = (TextureSource::Texture(id), Sampling::default());
    Cmd::from(ImageCmd { source, src: all, dst: all, radii: [0.0; 4], sampling, tint: Color::WHITE })
}

/// A shader with the uniforms every one has. `body` is what comes after them.
fn program(body: &str) -> Rc<ShaderProgram> {
    const HEAD: &str = "#version 440
layout(location=0) in vec2 qt_TexCoord0;
layout(location=0) out vec4 color;
layout(std140,binding=0) uniform buf { mat4 qt_Matrix; float qt_Opacity; } ubuf;
";
    Rc::new(dux_qsb::load(None, Some([HEAD, body].concat().as_bytes())).unwrap())
}

/// The most that a channel differs by, and in how many pixels.
pub(super) fn apart(a: &Pixels, b: &Pixels) -> (u8, usize) {
    let each = a.rgba.as_chunks::<4>().0.iter().zip(b.rgba.as_chunks::<4>().0);
    let off = each.map(|(a, b)| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0));
    off.fold((0, 0), |(most, n), v| (most.max(v), n + usize::from(v > 0)))
}

/// The box around what differs.
fn differs(a: &Pixels, b: &Pixels) -> String {
    let mut r = [u32::MAX, u32::MAX, 0, 0];
    for (i, (x, y)) in a.rgba.as_chunks::<4>().0.iter().zip(b.rgba.as_chunks::<4>().0).enumerate() {
        let (at, down) = (i as u32 % a.width, i as u32 / a.width);
        if x.iter().zip(y).any(|(x, y)| x.abs_diff(*y) > 1) {
            r = [r[0].min(at), r[1].min(down), r[2].max(at + 1), r[3].max(down + 1)];
        }
    }
    let i = (r[1] * a.width + r[0]) as usize * 4;
    let at = |p: &Pixels| p.rgba.get(i..i + 4).map(<[u8]>::to_vec);
    format!("{r:?}, there {:?} and {:?}", at(a), at(b))
}

#[test]
fn what_is_left_out_is_not_missed() {
    let text = Rc::new(RuneText::default());
    let _turn = crate::gpu::turn();
    let mut p = Painter::new(Warm::new(false).unwrap(), text.clone());
    let mut d = Dice(3);
    let (mut worst, mut spared) = (0, 0.0);
    for i in 0..120 {
        let f = frame(list(&mut d, &text, 2));
        let scale = d.one(&[1.0, 1.0, 1.25, 2.0]);
        let mut shot = |plainly| {
            p.scene.plainly = plainly;
            p.parts.lists.clear();
            let first = p.render(&f, scale).unwrap();
            let shaded = super::Shaded::of(&p.scene);
            // From what was kept.
            for _ in 0..2 {
                assert_eq!(apart(&first, &p.render(&f, scale).unwrap()), (0, 0), "frame {i} again");
            }
            (first, shaded.blended + shaded.plain)
        };
        let ((whole, all), (cut, some)) = (shot(true), shot(false));
        let (most, n) = apart(&whole, &cut);
        assert!(
            most <= 1,
            "frame {i} at {scale}: {n} pixels by up to {most} in {}\n{:?}",
            differs(&whole, &cut),
            f.list
        );
        worst = worst.max(n);
        spared += 1.0 - some as f64 / all.max(1) as f64;
    }
    assert!(spared > 10.0, "{spared}");
    println!("{worst} pixels off by one at most, {:.0}% spared", spared / 1.2);
}

#[test]
fn a_frame_before_all_pipelines_are_there_looks_the_same() {
    let text = Rc::new(RuneText::default());
    let _turn = crate::gpu::turn();
    let mut p = Painter::new(Warm::new(false).unwrap(), text.clone());
    let mut d = Dice(11);
    for i in 0..40 {
        let f = frame(list(&mut d, &text, 2));
        let ready = p.render(&f, 1.25).unwrap();
        p.parts.lists.clear();
        p.parts.quads.later.stalled = true;
        let early = p.picture(&f, 1.25, false).unwrap();
        assert!(!p.restless(), "nothing here has to wait");
        p.parts.lists.clear();
        let (most, n) = apart(&ready, &early);
        assert!(most <= 5, "frame {i}: {n} pixels by up to {most} in {}\n{:?}", differs(&ready, &early), f.list);
    }
}

/// Something in a window that changes now and then.
struct Part {
    id: u64,
    kind: u32,
    at: Affine,
    opacity: f32,
    list: Rc<DisplayList>,
    revision: u64,
    /// In the texture of those that have one.
    size: Size,
}

/// A window drawn by a painter of its own.
struct World {
    text: Rc<RuneText>,
    painter: Painter,
    dice: Dice,
    parts: Vec<Part>,
    next: u64,
    has_pieces: bool,
    /// Goes after the GPU.
    _turn: Option<crate::gpu::Turn>,
}

impl World {
    fn new(seed: u32) -> Self {
        let text = Rc::new(RuneText::default());
        let _turn = crate::gpu::turn();
        let painter = Painter::new(Warm::new(false).unwrap(), text.clone());
        Self { text, painter, dice: Dice(seed), parts: Vec::new(), next: 0, has_pieces: false, _turn }
    }

    fn part(&mut self) -> Part {
        let d = &mut self.dice;
        self.next += 1;
        #[cfg(feature = "native")]
        if self.has_pieces && self.next.is_multiple_of(2) {
            let cmds = (0..3).map(|i| piece(d, &self.text, i == 0, i == 1).0).collect();
            return Part {
                id: self.next,
                kind: 0,
                at: Affine::translate(d.length(60), d.length(60)),
                opacity: 1.0,
                size: Size::new(160.0, 120.0),
                list: Rc::new(DisplayList { cmds }),
                revision: 0,
            };
        }
        Part {
            id: self.next,
            kind: d.one(&[0, 0, 0, 1, 2, 3, 4]),
            at: Affine::translate(d.length(100), d.length(80)),
            opacity: 1.0,
            size: Size::new(40.0 + f64::from(d.below(100)), 30.0 + f64::from(d.below(80))),
            list: list(d, &self.text, 1),
            revision: 0,
        }
    }

    /// Has the platform's texture of a part change, without a new list.
    fn show(&mut self, i: usize) {
        let rgba = (0..64).map(|i| if i % 4 == 3 { 255 } else { self.dice.below(256) as u8 }).collect();
        let pixels = Rc::new(Pixels { width: 4, height: 4, rgba });
        self.painter.set_external(self.parts[i].id, Some(ExternalFrame::Pixels(pixels))).unwrap();
    }

    fn change(&mut self) {
        let what = if self.parts.len() < 4 { 0 } else { self.dice.below(12) };
        let i = self.dice.below(self.parts.len().max(1) as u32) as usize;
        match what {
            0 => {
                let new = self.part();
                self.parts.insert(i, new);
                self.show(i);
            }
            1 => drop(self.parts.remove(i)),
            2 => self.parts.swap(0, i),
            3 => self.parts[i].at = Affine::translate(self.dice.length(100), self.dice.length(80)),
            4 => self.parts[i].at = Affine::scale(1.0 + self.dice.length(3) / 4.0, 1.25),
            5 => self.parts[i].opacity = self.dice.one(&[1.0, 0.7, 0.4, 0.0]),
            6 => {
                self.parts[i].list = list(&mut self.dice, &self.text, 1);
                self.parts[i].revision += 1;
            }
            7 => {
                let r = self.parts[i].at.0;
                self.parts[i].at = Affine::translate(r[4] + 3.0, r[5] - 2.0);
            }
            8 if self.parts[i].kind == 4 => self.show(i),
            8 => {}
            // One thing in one of them, mostly.
            _ => {
                let mut cmds = self.parts[i].list.cmds.clone();
                let new = list(&mut self.dice, &self.text, 0);
                let at = self.dice.below(cmds.len() as u32) as usize;
                if let (Some(Cmd::Rect(_) | Cmd::Text(_) | Cmd::Shadow(_) | Cmd::Image(_)), Some(Cmd::Rect(new))) =
                    (cmds.get(at), new.cmds.first())
                {
                    cmds[at] = Cmd::Rect(new.clone());
                }
                self.parts[i].list = Rc::new(DisplayList { cmds });
                self.parts[i].revision += 1;
            }
        }
    }

    fn frame(&self) -> Frame {
        let mut cmds = Vec::new();
        for p in &self.parts {
            let (id, rect) = (TextureId(p.id), Rect::new(0.0, 0.0, p.size.w, p.size.h));
            let source = TextureSource::Texture(id);
            let layer = |what| {
                let (source_rect, revision) = (rect, p.revision);
                let list = p.list.clone();
                let def = TextureDef { id, list, source_rect, size: None, mipmap: false, samples: 0, revision };
                Rc::new(DisplayList { cmds: vec![Cmd::from(def), what] })
            };
            let list = match p.kind {
                1 => layer(shown(id, rect)),
                2 => layer(Cmd::from(EffectCmd {
                    colorization_color: Color::BLACK,
                    shadow: Some(EffectShadow {
                        color: Color::BLACK,
                        opacity: 0.8,
                        blur: 8.0,
                        offset: Point::new(2.0, 3.0),
                        scale: 1.0,
                    }),
                    ..EffectCmd::new(source, rect)
                })),
                3 => Rc::new(DisplayList { cmds: vec![Cmd::Group(p.list.clone())] }),
                4 => {
                    let (source, src) = (TextureSource::External(p.id), Rect::new(0.0, 0.0, 4.0, 4.0));
                    let (radii, tint, sampling) = ([4.0; 4], Color::WHITE, Sampling::default());
                    let image = ImageCmd { source, src, dst: rect, radii, sampling, tint };
                    Rc::new(DisplayList { cmds: vec![Cmd::from(image)] })
                }
                _ => p.list.clone(),
            };
            cmds.push(Cmd::Child { transform: p.at, opacity: p.opacity, list });
        }
        frame(Rc::new(DisplayList { cmds }))
    }
}

fn read(p: &Painter, target: &Offscreen) -> Pixels {
    finish(&p.gpu.device, PATIENCE).unwrap();
    Pixels { width: target.width, height: target.height, rgba: target.read(&p.gpu.device).into() }
}

/// Pictures that keep what was drawn before and get what changed, against ones drawn from nothing.
#[test]
fn what_changed_is_all_there_is_to_draw() {
    draws_what_changed(0..8, false);
}

#[cfg(feature = "native")]
#[test]
fn what_changed_is_all_there_is_to_draw_with_native_pieces() {
    draws_what_changed(20..24, true);
}

fn draws_what_changed(seeds: std::ops::Range<u32>, has_pieces: bool) {
    let size = (200, 160);
    let (mut drawn, mut partly) = (0, 0);
    for seed in seeds {
        let (mut a, mut b) = (World::new(seed), World::new(seed));
        (a.has_pieces, b.has_pieces) = (has_pieces, has_pieces);
        let target = |w: &World| Offscreen::with_format(&w.painter.gpu.device, size.0, size.1, FORMAT);
        let (images, whole) = ([(); 3].map(|()| target(&a)), target(&b));
        let mut kept = Kept::default();
        let mut turns = Dice(seed + 77);
        for step in 0..150 {
            let (fa, fb) = (a.frame(), b.frame());
            b.painter.parts.lists.clear();
            b.painter.parts.images.forget_drawn();
            for _ in 0..2 {
                b.painter.paint(&fb, 1.0, &whole.view, size, |e| whole.copy(e));
            }
            let truth = read(&b.painter, &whole);
            // A software renderer rounds differently with another one, and only what is drawn again counts here.
            a.painter.viewport = b.painter.viewport;
            // Which image comes next, and whether it holds something, is up to the window system.
            let i = turns.below(3) as usize;
            let mut region = Region::default();
            for again in [false, true] {
                a.painter.prepare(&fa, 1.0, size);
                a.painter.compare(&mut kept, size, fa.clear);
                let now = kept.draw(Some((i, again || turns.below(20) > 0)));
                let problems = a.painter.draw(Some((&images[i].view, &now)), |e| images[i].copy(e));
                assert!(problems.is_empty(), "{problems:?}");
                region.join(&now);
                kept.show();
            }
            let got = read(&a.painter, &images[i]);
            let (most, n) = apart(&truth, &got);
            assert!(
                most <= 1,
                "seed {seed}, step {step}: {n} pixels by up to {most} in {} after drawing {region:?}\n{:?}",
                differs(&truth, &got),
                fa.list
            );
            drawn += 1;
            partly += usize::from(!region.covers(size));
            a.change();
            b.change();
        }
    }
    assert!(partly * 5 > drawn * 2, "{partly} of {drawn}");
    println!("{partly} of {drawn} drawn in part");
}

#[cfg(feature = "native")]
#[test]
fn a_plain_piece_looks_as_rune_draws_it() {
    let text = Rc::new(RuneText::default());
    let _turn = crate::gpu::turn();
    let mut p = Painter::new(Warm::new(false).unwrap(), text.clone());
    let target = Offscreen::with_format(&p.gpu.device, 200, 160, FORMAT);
    let mut d = Dice(5);
    for i in 0..120 {
        let is_cut = i % 2 == 0;
        // Before the shaders for shadows and clipped boxes are there.
        let is_early = i % 3 == 0;
        let (ours, runes) = piece(&mut d, &text, is_cut, is_early);
        let radii = d.one(&[[0.0; 4], [0.0; 4], [9.0; 4]]);
        // Rune's go through a texture in a rounded clip, and the fill below their borders shines through soft edges.
        let is_whole = is_cut || is_early || radii != [0.0; 4];
        let by = [d.length(20), d.length(20)].map(|v| if is_whole { v.floor() } else { v });
        let transform = Affine::translate(by[0], by[1]);
        let opacity = d.one(&[1.0, 1.0, 0.5]);
        let clip = d.one(&[Rect::new(0.0, 0.0, 200.0, 160.0), Rect::new(40.0, 40.0, 50.0, 50.0)]);
        let mut shot = |cmd: Cmd, stalled: bool| {
            p.parts.quads.later.stalled = stalled;
            let clip = Cmd::PushClip(Clip { rect: clip, radii });
            let cmds = vec![clip, Cmd::Save { transform, opacity }, cmd, Cmd::Restore, Cmd::PopClip];
            let f = frame(Rc::new(DisplayList { cmds }));
            assert!(p.paint(&f, 1.0, &target.view, (200, 160), |e| target.copy(e)).is_empty());
            (read(&p, &target), p.scene.passes.len())
        };
        let ((ours, passes), (runes, _)) = (shot(ours, is_early), shot(runes, false));
        let is_round = radii != [0.0; 4];
        // Only pictures in two rounded clips need a texture.
        assert!(passes == 1 || is_round && !is_early, "{i}: {passes} passes");
        // Corners are cut once in a texture, and each thing by itself without. An edge that is also the clip's fades
        // once within a pixel, not twice.
        let (most, close) = if is_round || is_early || !is_whole { (80, 3) } else { (0, 1) };
        let far = runes.rgba.iter().zip(&*ours.rgba).filter(|(a, b)| a.abs_diff(**b) > close).count();
        assert!(far <= most, "{i}: {far} by up to {} in {}", apart(&runes, &ours).0, differs(&runes, &ours));
    }
}

/// A box, one in colours around its middle, and a row that fades out below.
#[cfg(feature = "native")]
fn rare_piece(text: &RuneText) -> Cmd {
    use rune_paint::{Instance, KIND_RADIAL, KIND_RECT, pack_fade};

    let plain = Instance {
        rect: [10.0, 10.0, 50.0, 20.0],
        fill: [1.0, 0.0, 0.0, 1.0],
        params: [0.0, KIND_RECT, 0.0, 1.0],
        clip: [0.0, 0.0, 200.0, 100.0],
        ..bytemuck::Zeroable::zeroed()
    };
    let colours = Instance { rect: [70.0, 10.0, 50.0, 20.0], uv: [25.0, 10.0, -1.0, 0.0], ..plain };
    let colours = Instance { border: [0.0, 1.0, 0.0, 1.0], params: [0.0, KIND_RADIAL, 0.0, 1.0], ..colours };
    let fades = Instance {
        rect: [10.0, 80.0, 50.0, 30.0],
        fade: pack_fade([0.0, 0.0, 0.0, 20.0], [0.0; 4], [0.0; 4]),
        ..plain
    };
    super::flatten::fragment(Rect::new(0.0, 0.0, 200.0, 120.0), 1.0, &[plain, colours, fades], text.residency(|| {}))
}

#[test]
fn a_texture_is_kept_for_each_scale() {
    let text = Rc::new(RuneText::default());
    let _turn = crate::gpu::turn();
    let mut p = Painter::new(Warm::new(false).unwrap(), text.clone());
    let list =
        Rc::new(DisplayList { cmds: vec![Cmd::from(filled(Rect::new(0.0, 0.0, 200.0, 160.0), Color::WHITE, false))] });
    let mut shot = |scale: f64, size: Option<(u32, u32)>| {
        let (id, all) = (TextureId(7), Rect::new(0.0, 0.0, 200.0, 160.0));
        let def = TextureDef { id, list: list.clone(), source_rect: all, size, mipmap: false, samples: 0, revision: 1 };
        let cmds = vec![Cmd::from(def), shown(id, all)];
        let shot = p.render(&frame(Rc::new(DisplayList { cmds })), scale).unwrap();
        (p.scene.passes.len(), shot)
    };
    // A window at scale 2, of which a picture is taken at 1.
    let (first, window) = shot(2.0, None);
    let (made, picture) = shot(1.0, None);
    assert_eq!((first, made), (2, 2));
    for (scale, before) in [(2.0, &window), (1.0, &picture)] {
        let (passes, now) = shot(scale, None);
        assert!(passes == 1 && now.rgba == before.rgba, "{passes} at {scale}");
    }
    // With a size of its own, one does for both.
    assert_eq!([1.0, 2.0].map(|scale| shot(scale, Some((50, 40))).0), [2, 1]);
    // And not the one it had without.
    assert_eq!([2.0, 1.0].map(|scale| shot(scale, None).0), [2, 2]);
}

/// The second has the texture of the first's picture, which is gone by then.
#[test]
fn two_windows_of_a_turn_keep_their_pictures() {
    let _turn = crate::gpu::turn();
    let mut p = Painter::new(Warm::new(false).unwrap(), Rc::new(RuneText::default()));
    let all = Rect::new(0.0, 0.0, 8.0, 8.0);
    let targets = [[200, 0, 0, 255], [0, 0, 200, 255]].map(|color: [u8; 4]| {
        let rgba = color.repeat(64).into_iter().collect();
        let source = TextureSource::Pixels(Rc::new(Pixels { width: 8, height: 8, rgba }));
        let (sampling, tint) = (Sampling::default(), Color::WHITE);
        let image = ImageCmd { source, src: all, dst: all, radii: [0.0; 4], sampling, tint };
        let list = Rc::new(DisplayList { cmds: vec![Cmd::from(image)] });
        let target = Offscreen::with_format(&p.gpu.device, 8, 8, FORMAT);
        p.prepare(&Frame { list, size: Size::new(8.0, 8.0), clear: Color::TRANSPARENT }, 1.0, (8, 8));
        p.draw_held(Some((&target.view, &Region::whole((8, 8)))), |e| target.copy(e));
        target
    });
    p.send();
    let shown = targets.map(|t| read(&p, &t).rgba[..4].to_vec());
    assert_eq!(shown, [[0, 0, 200, 255], [200, 0, 0, 255]]);
}

/// Another program gives the next picture for the same texture before the first is submitted.
#[test]
#[cfg(target_os = "linux")]
fn two_windows_of_a_turn_keep_what_another_program_drew() {
    use super::images::{ClientPicture, ClientPixels, Like};
    let _turn = crate::gpu::turn();
    let mut p = Painter::new(Warm::new(false).unwrap(), Rc::new(RuneText::default()));
    let all = Rect::new(0.0, 0.0, 8.0, 8.0);
    let mut number = 0;
    let targets = [[200, 0, 0, 255], [0, 0, 200, 255]].map(|color: [u8; 4]| {
        number += 1;
        let like = Like { size: (8, 8), format: rune_gpu::TextureFormat::Rgba8Unorm, opaque: true };
        let pixels = ClientPixels { bytes: std::sync::Arc::new(color.repeat(64)), like, damage: None };
        p.set_client(3, Some((number, ClientPicture::Pixels(pixels)))).unwrap();
        let (sampling, tint) = (Sampling::default(), Color::WHITE);
        let image =
            ImageCmd { source: TextureSource::External(3), src: all, dst: all, radii: [0.0; 4], sampling, tint };
        let list = Rc::new(DisplayList { cmds: vec![Cmd::from(image)] });
        let target = Offscreen::with_format(&p.gpu.device, 8, 8, FORMAT);
        p.prepare(&Frame { list, size: Size::new(8.0, 8.0), clear: Color::TRANSPARENT }, 1.0, (8, 8));
        p.draw_held(Some((&target.view, &Region::whole((8, 8)))), |e| target.copy(e));
        target
    });
    p.send();
    let shown = targets.map(|t| read(&p, &t).rgba[..4].to_vec());
    assert_eq!(shown, [[0, 0, 200, 255], [200, 0, 0, 255]]);
}

#[test]
fn a_mask_retry_reuses_targets_and_redraws_their_pixels() {
    let _turn = crate::gpu::turn();
    let make = || Painter::new(Warm::new(false).unwrap(), Rc::new(RuneText::default()));
    let (mut retry, mut ready) = (make(), make());
    assert!(ready.parts.masks.make_room(&ready.gpu, 1));
    assert!(ready.parts.masks.make_room(&ready.gpu, 2));
    let generation = ready.parts.masks.generation;
    let all = Rect::new(0.0, 0.0, 64.0, 64.0);
    let rect = filled(all, Color::from_u8(91, 137, 203, 128), false);
    let def = TextureDef {
        id: TextureId(7),
        list: Rc::new(DisplayList { cmds: vec![Cmd::from(rect)] }),
        source_rect: all,
        size: None,
        mipmap: false,
        samples: 0,
        revision: 1,
    };
    let path = PathCmd {
        path: Rc::new(Path(vec![
            PathEl::Move(Point::new(10.0, 80.0)),
            PathEl::Line(Point::new(2250.0, 90.0)),
            PathEl::Line(Point::new(1100.0, 110.0)),
            PathEl::Close,
        ])),
        fill: Some((Paint::Solid(Color::WHITE), FillRule::NonZero)),
        stroke: None,
        antialias: true,
    };
    let f = Frame {
        list: Rc::new(DisplayList {
            cmds: vec![
                Cmd::from(def.clone()),
                shown(def.id, all),
                Cmd::from(path),
                Cmd::from(TextureDef { id: TextureId(8), list: Rc::new(DisplayList::default()), ..def }),
            ],
        }),
        size: Size::new(2300.0, 120.0),
        clear: Color::TRANSPARENT,
    };
    let expected = ready.render(&f, 1.0).unwrap();
    let got = retry.render(&f, 1.0).unwrap();
    assert_eq!(ready.parts.masks.generation, generation);
    assert!(retry.parts.masks.generation >= 2);
    assert_eq!(retry.parts.images.targets_made, 1);
    assert_eq!(ready.parts.images.targets_made, 1);
    assert_eq!(got.rgba, expected.rgba);
}

#[test]
fn an_abandoned_empty_target_needs_a_full_clear() {
    let _turn = crate::gpu::turn();
    let mut p = Painter::new(Warm::new(false).unwrap(), Rc::new(RuneText::default()));
    let images = &mut p.parts.images;
    images.tick(1.0);
    let id = images.defined(TextureId(7), false);
    let size = (64, 64);
    let mut marks = super::damage::Marks::default();
    let def = TextureDef {
        id: id.0,
        list: Rc::default(),
        source_rect: Rect::default(),
        size: None,
        mipmap: false,
        samples: 0,
        revision: 1,
    };
    let (first, _) = images.target(&p.gpu, id, size, &def, &mut marks).unwrap();
    for _ in 0..3 {
        images.spoil();
        assert!(!images.fresh(&p.gpu, id, size, &def));
        let (again, region) = images.target(&p.gpu, id, size, &def, &mut marks).unwrap();
        assert_eq!(first[0].texture(), again[0].texture());
        assert!(region.covers(size));
    }
    assert_eq!(images.targets_made, 1);
    images.spoil();
    images.rest();
    assert_eq!(images.drawn(), 0);
}

#[test]
fn a_uniform_source_in_operand_has_the_same_pixels_at_one_texel() {
    let _turn = crate::gpu::turn();
    let mut p = Painter::new(Warm::new(false).unwrap(), Rc::new(RuneText::default()));
    let program = program(
        "layout(binding=1) uniform sampler2D dst;
layout(binding=2) uniform sampler2D src;
void main() { color=texture(src,qt_TexCoord0)*texture(dst,qt_TexCoord0).a*ubuf.qt_Opacity; }
",
    );
    let all = Rect::new(0.0, 0.0, 32.0, 24.0);
    let fill = |rect, alpha| Cmd::from(filled(rect, Color::rgba(0.37, 0.61, 0.83, alpha), true));
    for scale in [1.0, 1.25, 2.0] {
        for alpha in [0.5, 1.0] {
            for destination in [false, true] {
                for transformed in [false, true] {
                    let colour = if transformed {
                        vec![
                            Cmd::Save { transform: Affine::scale(2.0, 2.0), opacity: 1.0 },
                            fill(Rect::new(0.0, 0.0, 16.0, 12.0), alpha),
                            Cmd::Restore,
                        ]
                    } else {
                        vec![fill(all, alpha)]
                    };
                    let pattern = vec![
                        fill(Rect::new(0.25, 1.5, 25.5, 17.25), 0.375),
                        fill(Rect::new(11.0, 7.0, 19.0, 16.0), 0.75),
                    ];
                    let operands = if destination { [colour, pattern] } else { [pattern, colour] };
                    let render = |p: &mut Painter, small| {
                        let mut cmds = Vec::new();
                        for (i, operand) in operands.iter().enumerate() {
                            cmds.push(Cmd::from(TextureDef {
                                id: TextureId(i as u64 + 1),
                                list: Rc::new(DisplayList { cmds: operand.clone() }),
                                source_rect: all,
                                size: (small && i == usize::from(!destination)).then_some((1, 1)),
                                mipmap: false,
                                samples: 0,
                                revision: 1,
                            }));
                        }
                        cmds.push(Cmd::from(ShaderCmd {
                            uniforms: vec![0; program.uniform_size as usize],
                            program: program.clone(),
                            rect: all,
                            textures: [1, 2]
                                .map(|id| (TextureSource::Texture(TextureId(id)), Sampling::default()))
                                .into(),
                            blend: true,
                            mesh: (1, 1),
                        }));
                        p.parts.images.forget_drawn();
                        p.render(
                            &Frame {
                                list: Rc::new(DisplayList { cmds }),
                                size: Size::new(32.0, 24.0),
                                clear: Color::TRANSPARENT,
                            },
                            scale,
                        )
                        .unwrap()
                    };
                    let expected = render(&mut p, false);
                    let got = render(&mut p, true);
                    assert_eq!(
                        got.rgba, expected.rgba,
                        "scale={scale} alpha={alpha} destination={destination} transformed={transformed}"
                    );
                }
            }
        }
    }
}

#[test]
fn an_empty_layer_is_transparent_before_and_after_content() {
    let _turn = crate::gpu::turn();
    let mut p = Painter::new(Warm::new(false).unwrap(), Rc::new(RuneText::default()));
    let all = Rect::new(0.0, 0.0, 200.0, 160.0);
    let program = program(
        "layout(binding=1) uniform sampler2D source;
void main() { color=texture(source,qt_TexCoord0)*ubuf.qt_Opacity; }
",
    );
    let plain = filled(all, Color::from_u8(91, 137, 203, 255), false);
    for (revision, content) in [false, true, false, true, false].into_iter().enumerate() {
        let cmds = if content { vec![Cmd::from(plain.clone())] } else { Vec::new() };
        let expected = p.render(&frame(Rc::new(DisplayList { cmds: cmds.clone() })), 1.0).unwrap();
        let def = TextureDef {
            id: TextureId(7),
            list: Rc::new(DisplayList { cmds }),
            source_rect: all,
            size: None,
            mipmap: false,
            samples: 0,
            revision: revision as u64,
        };
        let shader = ShaderCmd {
            uniforms: vec![0; program.uniform_size as usize],
            program: program.clone(),
            rect: all,
            textures: vec![(TextureSource::Texture(def.id), Sampling::default())],
            blend: true,
            mesh: (1, 1),
        };
        let f = frame(Rc::new(DisplayList { cmds: vec![Cmd::from(def), Cmd::from(shader)] }));
        let got = p.render(&f, 1.0).unwrap();
        assert_eq!(got.rgba, expected.rgba, "content={content}");
        assert_eq!(p.parts.images.drawn(), usize::from(content));
        assert_eq!(p.parts.images.targets_made, revision.div_ceil(2));
    }
}

/// As a window leaves them behind on its way to a screen of another scale.
#[test]
fn a_texture_goes_once_its_scale_is_gone() {
    let _turn = crate::gpu::turn();
    let mut p = Painter::new(Warm::new(false).unwrap(), Rc::new(RuneText::default()));
    let mut kept = |scale: f64, rest: bool| {
        let all = Rect::new(0.0, 0.0, 20.0, 20.0);
        let plain = Cmd::from(filled(all, Color::WHITE, false));
        let (id, list) = (TextureId(7), Rc::new(DisplayList { cmds: vec![plain] }));
        let def = TextureDef { id, list, source_rect: all, size: None, mipmap: false, samples: 0, revision: 1 };
        let cmds = vec![Cmd::from(def), shown(id, all)];
        p.render(&frame(Rc::new(DisplayList { cmds })), scale).unwrap();
        if rest {
            p.rest();
        }
        p.parts.images.drawn()
    };
    assert_eq!([kept(2.0, false), kept(1.0, false)], [1, 2]);
    assert_eq!((2..super::images::KEEP).map(|_| kept(1.0, false)).min(), Some(2));
    assert_eq!(kept(1.0, false), 1);
    // Sooner when nothing moves any more.
    assert_eq!([kept(2.0, false), kept(2.0, true)], [2, 1]);
}

#[cfg(feature = "native")]
#[test]
fn a_plain_piece_that_is_scaled_needs_no_texture() {
    let text = Rc::new(RuneText::default());
    let _turn = crate::gpu::turn();
    let mut p = Painter::new(Warm::new(false).unwrap(), text.clone());
    let mut d = Dice(6);
    for i in 0..60 {
        let (ours, runes) = piece(&mut d, &text, i % 2 == 0, true);
        let by = d.one(&[0.8, 0.96, 1.3]);
        let transform = Affine([by, 0.0, 0.0, by, d.length(20), d.length(20)]);
        let opacity = d.one(&[1.0, 0.5]);
        let mut shot = |cmd: Cmd| {
            let cmds = vec![Cmd::Save { transform, opacity }, cmd, Cmd::Restore];
            let shot = p.render(&frame(Rc::new(DisplayList { cmds })), 1.0).unwrap();
            (shot, p.scene.passes.len())
        };
        let ((ours, passes), (runes, others)) = (shot(ours), shot(runes));
        assert_eq!((passes, others), (1, 2));
        let (most, n) = apart(&runes, &ours);
        // Edges and cuts are sharp here, and smeared by a texture.
        assert!(most < 130, "{i}: {n} pixels by up to {most} in {}", differs(&runes, &ours));
    }
}

#[cfg(feature = "native")]
#[test]
fn gradients_grow_with_their_piece() {
    use rune_paint::{Instance, KIND_GRADIENT, KIND_RADIAL};

    let text = Rc::new(RuneText::default());
    let _turn = crate::gpu::turn();
    let mut p = Painter::new(Warm::new(false).unwrap(), text.clone());
    // At its own size, and at twice that: a line's steps get smaller.
    let all = [
        (KIND_GRADIENT, [[0.0, 0.0, 1.0, 1.0]; 2]),
        (KIND_RADIAL, [[9.0, 7.0, 14.0, 14.0], [18.0, 14.0, 28.0, 28.0]]),
        (KIND_RADIAL, [[0.02, 0.01, 0.0, 0.0], [0.01, 0.005, 0.0, 0.0]]),
    ];
    for (kind, uv) in all {
        let mut shot = |made_for: f32, uv| {
            let instance = Instance {
                rect: [10.0, 10.0, 40.0, 30.0].map(|v| v * made_for),
                fill: [1.0, 0.0, 0.0, 1.0],
                border: [0.0, 1.0, 0.0, 1.0],
                params: [0.0, kind, 0.0, 1.0],
                uv,
                clip: [0.0, 0.0, 200.0, 160.0],
                ..bytemuck::Zeroable::zeroed()
            };
            let by = f64::from(2.0 / made_for);
            let area = Rect::new(0.0, 0.0, 200.0 / by, 160.0 / by);
            let piece = super::flatten::fragment(area, 1.0, &[instance], text.residency(|| {}));
            let transform = Affine([by, 0.0, 0.0, by, 0.0, 0.0]);
            let cmds = vec![Cmd::Save { transform, opacity: 1.0 }, piece, Cmd::Restore];
            p.render(&frame(Rc::new(DisplayList { cmds })), 1.0).unwrap()
        };
        let (grown, made) = (shot(1.0, uv[0]), shot(2.0, uv[1]));
        let (most, n) = apart(&grown, &made);
        assert!(most <= 1, "{kind}: {n} pixels by up to {most} in {}", differs(&grown, &made));
    }
}

#[cfg(feature = "native")]
#[test]
fn what_only_rune_draws_comes_in_a_later_frame() {
    let text = Rc::new(RuneText::default());
    let _turn = crate::gpu::turn();
    let f = frame(Rc::new(DisplayList { cmds: vec![rare_piece(&text)] }));
    let shot = |p: &mut Painter| {
        let target = Offscreen::with_format(&p.gpu.device, 200, 160, FORMAT);
        assert!(p.paint(&f, 1.0, &target.view, (200, 160), |e| target.copy(e)).is_empty());
        read(p, &target)
    };
    let at = |p: &Pixels, x: usize, y: usize| <[u8; 4]>::try_from(&p.rgba[(y * 200 + x) * 4..][..4]).unwrap();
    let whole = shot(&mut Painter::new(Warm::new(false).unwrap(), text.clone()));
    let mut p = Painter::new(Warm::new(true).unwrap(), text);
    p.parts.quads.later.stalled = true;
    let first = shot(&mut p);
    assert!(p.restless());
    let (red, none) = (at(&whole, 20, 20), at(&whole, 0, 0));
    assert_eq!([at(&first, 20, 20), at(&first, 80, 20)], [red, none]);
    // It ends at once until it can fade.
    assert_eq!([at(&first, 20, 99), at(&first, 20, 100)], [red, none]);
    assert_ne!(at(&whole, 20, 99), red);
    p.parts.quads.later.stalled = false;
    while p.restless() {
        shot(&mut p);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(apart(&whole, &shot(&mut p)), (0, 0));
}

/// With `MESA_SHADER_CACHE_DISABLE=1`, or the driver has them from before.
#[test]
#[ignore = "a measurement"]
fn what_each_pipeline_takes() {
    use super::later::Shape;

    let _turn = crate::gpu::turn();
    let p = Painter::new(Warm::new(false).unwrap(), Rc::new(RuneText::default()));
    let later = &p.parts.quads.later;
    let time = |name: &str, make: &dyn Fn()| {
        let from = std::time::Instant::now();
        make();
        println!("{name}: {:.1} ms", from.elapsed().as_secs_f64() * 1e3);
    };
    time("quads", &|| _ = later.quads());
    time("hdr", &|| _ = later.hdr());
    time("effects", &|| _ = later.effects());
    let shapes = [Shape::Shadow, Shape::Clipped, Shape::Image, Shape::Stroke, Shape::Glyph];
    #[cfg(feature = "native")]
    let shapes = [&shapes[..], &[Shape::Native]].concat();
    for shape in shapes {
        time(&format!("{shape:?}"), &|| _ = later.shape(shape));
    }
}

#[test]
#[ignore = "needs an installed colour emoji font"]
fn fractional_layer_keeps_bitmap_glyphs() {
    let _turn = crate::gpu::turn();
    let text = Rc::new(RuneText::default());
    let mut p = Painter::new(Warm::new(false).unwrap(), text.clone());
    let cmd = TextCmd {
        layout: text.layout(&TextRequest::new("😀", FontSpec { pixel_size: 20.0, ..Default::default() })),
        origin: Point::new(4.0, 3.0),
        color: Color::WHITE,
        style: TextStyleEffect::Normal,
        render: TextRender::Native,
        selection: None,
    };
    let list = Rc::new(DisplayList { cmds: vec![Cmd::from(cmd)] });
    for (revision, width) in [(1, 100.0), (2, 99.75)] {
        let id = TextureId(7);
        let all = Rect::new(0.0, 0.0, width, 40.0);
        let def =
            TextureDef { id, list: list.clone(), source_rect: all, size: None, mipmap: false, samples: 0, revision };
        let cmds = vec![Cmd::from(def), shown(id, all)];
        let shot = p.render(&frame(Rc::new(DisplayList { cmds })), 1.0).unwrap();
        let yellow = shot.rgba.as_chunks::<4>().0.iter().filter(|c| c[0] > 170 && c[1] > 110 && c[2] < 120).count();
        assert!(yellow > 20, "{width}: {yellow} yellow pixels");
    }
}
