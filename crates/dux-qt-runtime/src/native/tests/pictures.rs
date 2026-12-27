use super::*;
use dux_quick::image::{ImageData, ImageProvider, ImageReply, add_image_provider};
use std::sync::Mutex;

macro_rules! framed {
    ($name:ident, $kind:ident) => {
        #[derive(QmlView)]
        #[qml($kind)]
        pub(super) struct $name {
            source: String,
            #[qml(pictures)]
            pictures: Pictures,
        }

        impl $name {
            fn render(&self, _: &mut Cx<Self>) -> El {
                let place = el().size(8., 8.);
                row().items_start().child(match self.pictures.get(&self.source, Size::new(8., 8.)) {
                    Some(picture) => place.pixels(&picture),
                    None => place.fill(color(super::super::Color::from_u8(0, 0, 255, 255))),
                })
            }
        }
    };
}

framed!(Framed, instant);
framed!(StillFramed, snapshot);

#[derive(Default)]
struct Asked(Mutex<Vec<(f64, f64)>>);

struct Provider(Arc<Asked>);

impl ImageProvider for Provider {
    fn request(&self, id: &str, size: Size, scale: f64, done: ImageReply) {
        self.0.0.lock().unwrap().push((size.w, scale));
        let side = (size.w * scale) as u32;
        let texel = match id {
            "half" => [100, 0, 0, 128],
            "sharp" if scale > 1. => [255, 0, 0, 255],
            _ => [0, 255, 0, 255],
        };
        let rgba = texel.repeat((side * side) as usize).into();
        done(Ok(ImageData::Pixels(Pixels { width: side, height: side, rgba })))
    }
}

#[test]
fn a_view_shows_what_an_image_would() {
    let off = Offscreen::default();
    for kind in ["Framed", "StillFramed"] {
        let qml = format!(
            r#"
            import QtQuick
            import Test.Native
            Rectangle {{
                width: 60; height: 32; color: "white"
                {kind} {{ source: "image://probe/full" }}
                {kind} {{ x: 10; source: "image://probe/full" }}
                {kind} {{ x: 20; source: "image://probe/half" }}
                Image {{ x: 30; width: 8; height: 8; sourceSize: "8x8"; source: "image://probe/half" }}
                {kind} {{ x: 40; source: "" }}
            }}"#
        );
        let (engine, scene, root) = scene(&off, Box::leak(qml.into_boxed_str()));
        scene.set_scale(2.);
        let asked = Arc::new(Asked::default());
        add_image_provider(&engine, "probe", Arc::new(Provider(asked.clone())));
        let image = item::children(&root)[3].clone();
        image.set(image.ty().slot(dux_engine::Atom::new("source")).unwrap(), "");
        image.set(image.ty().slot(dux_engine::Atom::new("source")).unwrap(), "image://probe/half");
        let mut shown = off.render(&scene.frame(Instant::now()).unwrap(), 2.).unwrap();
        assert_eq!(pixel(&shown, 88, 8), [0, 0, 255, 255], "{kind}");
        for _ in 0..30_000 {
            engine.poll();
            if let Some(frame) = scene.frame(Instant::now()) {
                shown = off.render(&frame, 2.).unwrap();
            }
            if pixel(&shown, 8, 8)[1] == 255 && pixel(&shown, 48, 8)[2] != 255 && pixel(&shown, 68, 8)[1] != 255 {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(pixel(&shown, 8, 8), [0, 255, 0, 255], "{kind}");
        assert_eq!(pixel(&shown, 28, 8), [0, 255, 0, 255], "{kind}");
        let (own, quick) = (pixel(&shown, 48, 8), pixel(&shown, 68, 8));
        assert!(own.iter().zip(quick).all(|(a, b)| a.abs_diff(b) <= 1), "{kind} {own:?} {quick:?}");
        assert!(asked.0.lock().unwrap().iter().all(|&request| request == (8., 2.)));
        root.destroy();
        engine.shut_down();
    }
}

#[test]
fn a_picture_comes_again_for_another_scale() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Rectangle { width: 60; height: 32; Framed { source: "image://probe/sharp" } }
    "#,
    );
    let asked = Arc::new(Asked::default());
    add_image_provider(&engine, "probe", Arc::new(Provider(asked.clone())));
    let shows = |scale: f64, wanted: [u8; 4]| {
        let is_there = || {
            engine.poll();
            std::thread::sleep(Duration::from_millis(1));
            let frame = scene.frame(Instant::now());
            frame.is_some_and(|frame| pixel(&off.render(&frame, scale).unwrap(), 4, 4) == wanted)
        };
        (0..5000).any(|_| is_there())
    };
    assert!(shows(1., [0, 255, 0, 255]));
    scene.set_scale(2.);
    let first = off.render(&scene.frame(Instant::now()).unwrap(), 2.).unwrap();
    assert_eq!(pixel(&first, 4, 4), [0, 255, 0, 255], "the one there is stays until then");
    assert!(shows(2., [255, 0, 0, 255]));
    assert_eq!(*asked.0.lock().unwrap(), [(8., 1.), (8., 2.)]);
    root.destroy();
    engine.shut_down();
}
