//! How long the first frame takes, and the longest one while the pipelines it did without are being made.
//!
//! `cargo bench -p dux-rune --bench start [-- FRAME]`. In frame `FRAME`, the first (0) if not told, a popup grows with
//! what the window has none of: a shadow, a blur, a gradient, a rounded clip and a colour glyph. Without the driver's
//! caches: `MESA_SHADER_CACHE_DISABLE=1`, or on macOS a new name for the binary.

use std::rc::Rc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use dux_rune::Offscreen;
use dux_scene::*;

const SIZE: Size = Size { w: 1100.0, h: 850.0 };
/// From one frame of a window to the next.
const REFRESH: Duration = Duration::from_micros(16_667);

fn list(cmds: Vec<Cmd>) -> Rc<DisplayList> {
    Rc::new(DisplayList { cmds })
}

fn rounded(rect: Rect, radius: f64, fill: Paint) -> Cmd {
    let border_color = Color::WHITE;
    Cmd::from(RectCmd { rect, radii: [radius; 4], fill, border: 0.0, border_color, antialias: true })
}

fn label(text: &dyn TextEngine, content: &str, origin: Point) -> Cmd {
    let font = FontSpec { pixel_size: 13.0, ..Default::default() };
    Cmd::from(TextCmd {
        layout: text.layout(&TextRequest::new(content, font)),
        origin,
        color: Color::WHITE,
        style: TextStyleEffect::Normal,
        render: TextRender::Qt,
        selection: None,
    })
}

fn window(text: &dyn TextEngine) -> Rc<DisplayList> {
    let mut cmds = Vec::new();
    for i in 0..200 {
        let at = Point::new(f64::from(i % 10) * 110.0, f64::from(i / 10) * 42.0);
        let shade = 0.2 + (i % 7) as f32 / 20.0;
        cmds.push(rounded(Rect::new(at.x, at.y, 106.0, 38.0), 8.0, Paint::Solid(Color::rgba(0.2, shade, 0.5, 1.0))));
        cmds.push(label(text, &format!("Event {i}"), Point::new(at.x + 8.0, at.y + 10.0)));
    }
    list(cmds)
}

fn popup(text: &dyn TextEngine) -> Rc<DisplayList> {
    let rect = Rect::new(300.0, 200.0, 400.0, 300.0);
    let from = rect.y + 40.0;
    let blurred = Rect::new(320.0, 380.0, 120.0, 80.0);
    let (id, whole) = (TextureId(1), Rect::new(0.0, 0.0, blurred.w, blurred.h));
    let inside = list(vec![rounded(whole, 6.0, Paint::Solid(Color::WHITE))]);
    let stops = [(0.0, Color::BLACK), (0.5, Color::WHITE), (1.0, Color::BLACK)];
    list(vec![
        Cmd::from(ShadowCmd {
            rect,
            radii: [16.0; 4],
            color: Color::rgba(0.0, 0.0, 0.0, 0.5),
            offset: Point::new(0.0, 4.0),
            blur: 24.0,
            spread: 0.0,
        }),
        rounded(rect, 16.0, Paint::Solid(Color::rgba(0.1, 0.1, 0.1, 1.0))),
        Cmd::PushClip(Clip { rect, radii: [16.0; 4] }),
        rounded(Rect::new(300.0, 200.0, 200.0, 40.0), 0.0, Paint::Solid(Color::WHITE)),
        rounded(
            Rect::new(320.0, from, 200.0, 100.0),
            4.0,
            Paint::Linear {
                from: Point::new(0.0, from),
                to: Point::new(0.0, from + 100.0),
                stops: Stops(stops.into()),
                spread: Spread::Pad,
            },
        ),
        Cmd::PopClip,
        label(text, "A smile: 😀", Point::new(540.0, 250.0)),
        Cmd::from(TextureDef {
            id,
            list: inside,
            source_rect: whole,
            size: None,
            mipmap: false,
            samples: 0,
            revision: 0,
        }),
        Cmd::from(EffectCmd {
            colorization_color: Color::BLACK,
            blur: 16.0,
            ..EffectCmd::new(TextureSource::Texture(id), blurred)
        }),
    ])
}

fn main() {
    let opens = std::env::args().skip(1).find_map(|a| a.parse::<usize>().ok()).unwrap_or(0);
    let off = Offscreen::default();
    let text = off.text();
    let (window, popup) = (window(&*text), popup(&*text));
    let start = Instant::now();
    off.warm_up();
    off.info();
    let ready = start.elapsed();
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let mut all = Vec::new();
    for i in 0..60 {
        let begun = Instant::now();
        // Something moves in each.
        let mut cmds = vec![Cmd::List(window.clone())];
        let at = Rect::new(i as f64 * 5.0, 840.0, 10.0, 10.0);
        cmds.push(rounded(at, 5.0, Paint::Solid(Color::WHITE)));
        if i >= opens {
            // It grows for ten frames.
            let zoom = 1.0 - 0.015 * 10usize.saturating_sub(i - opens) as f64;
            let transform = Affine([zoom, 0.0, 0.0, zoom, 500.0 * (1.0 - zoom), 350.0 * (1.0 - zoom)]);
            cmds.extend([Cmd::Save { transform, opacity: 1.0 }, Cmd::List(popup.clone()), Cmd::Restore]);
        }
        let cost = off.measure(&Frame { list: list(cmds), size: SIZE, clear: Color::BLACK }, 1.0).unwrap();
        all.push(ms(cost.cpu));
        if i == 0 {
            println!("start: {:.1} ms, {:.1} of it the first frame", ms(start.elapsed()), ms(start.elapsed() - ready));
        }
        sleep(REFRESH.saturating_sub(begun.elapsed()));
    }
    let (at, longest) = all.iter().enumerate().skip(1).max_by(|a, b| a.1.total_cmp(b.1)).unwrap();
    let last = all[50..].iter().sum::<f64>() / 10.0;
    println!(
        "popup in frame {opens}: {:.1} ms; the longest after the first is {at}: {longest:.1}, at the end {last:.2}",
        all[opens]
    );
    off.cool_down();
}
