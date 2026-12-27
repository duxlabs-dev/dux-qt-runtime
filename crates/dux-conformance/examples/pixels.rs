//! Rune half of tests/pixels/compare.py. Output is packed RGBA on white.
use dux_conformance::{desktop::Desktop, files};

use dux_controls::style::Style;
use dux_engine::Engine;
use dux_quick::{host::Host, item, window};
use dux_rune::Offscreen;
use dux_scene::{Color, Size};
use std::rc::Rc;
use std::time::{Duration, Instant};

// Only the widget fixtures give closed popup windows a Wayland blur property.
dux_engine::class! {
    EFFECT "BackgroundEffect", mod effect {
        attached: BLUR;
    }
}
dux_engine::class! {
    BLUR "Blur", mod blur {
        props { REGION "blurRegion": Ty::Object(""); }
    }
}

fn check_shaders(o: &dux_engine::Obj) {
    use dux_quick::shader::{SHADER, shader};
    if o.is_class(&SHADER) && o.num(shader::STATUS) != 0. {
        eprintln!("shader {}: {}", o.string(shader::FRAGMENT), o.string(shader::LOG));
    }
    for child in item::children(o) {
        check_shaders(&child)
    }
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [path, output, scale, wait] = args.as_slice() else {
        return Err("pixels FILE.qml OUTPUT.rgba SCALE WAIT_MS".into());
    };
    let scale = scale.parse::<f64>().map_err(|e| e.to_string())?;
    let wait = Duration::from_millis(wait.parse::<u64>().map_err(|e| e.to_string())?);
    let draw = Offscreen::default();
    let platform = Desktop::with_renderer(draw.text(), scale, draw.graphics_api());
    let engine = Engine::new(files::Files(std::env::var_os("PIXEL_IMPORT").map(Into::into)));
    engine.provide(Rc::new(Host::new(platform.clone())));
    dux_quick::register(&engine);
    if std::env::var_os("PIXEL_WIDGET_STUBS").is_some() {
        engine.register("Quickshell.Wayland", &[], &[("BackgroundEffect", &EFFECT)]);
    }
    dux_qt_labs::register(&engine);
    let style = Style::from_env(std::env::var("QT_QUICK_CONTROLS_STYLE").ok().as_deref());
    dux_controls::register_with_style(&engine, style);
    engine.on_warning(|w| eprintln!("{w}"));
    engine.on_log(|_, text| eprintln!("{text}"));
    let root = engine
        .create(&files::url_of(std::path::Path::new(path)))
        .map_err(|errors| errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n"))?;
    if !item::is_item(&root) {
        return Err("expected an Item root".into());
    }
    // Like QQuickView, give the item a Window for attached properties and responsive layouts.
    let view = dux_engine::Obj::of(&engine, &window::WINDOW);
    let scene = window::scene_of(&view).unwrap();
    let resize = || {
        let rect = item::geometry(&root);
        view.set(window::window::WIDTH, rect.w.round());
        view.set(window::window::HEIGHT, rect.h.round());
        scene.set_size(Size::new(rect.w.round(), rect.h.round()));
    };
    resize();
    scene.set_scale(scale);
    scene.set_color(Color::WHITE);
    item::set_parent_item(&root, Some(scene.content()));
    let start = Instant::now();
    loop {
        engine.poll();
        platform.turn();
        scene.advance(Instant::now());
        if start.elapsed() >= wait {
            break;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    let rect = item::geometry(&root);
    let (w, h) = (rect.w.round(), rect.h.round());
    if !(1.0..=8192.).contains(&(w * scale)) || !(1.0..=8192.).contains(&(h * scale)) {
        return Err(format!("invalid size {w}x{h} at {scale}x"));
    }
    resize();
    scene.advance(Instant::now());
    check_shaders(&root);
    let pixels = draw.render(&scene.draw(), scale)?;
    std::fs::write(output, pixels.rgba).map_err(|e| e.to_string())?;
    println!("{} {}", pixels.width, pixels.height);
    root.destroy();
    view.destroy();
    engine.shut_down();
    Ok(())
}
