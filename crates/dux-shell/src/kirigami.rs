//! Kirigami icons use the same theme as Quickshell, but choose their own fallback on failure.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dux_engine::{Engine, Native, Obj, SigId, Slot, Value, WeakObj, class};
use dux_quick::{
    clock, image,
    item::{
        self,
        item::{HEIGHT, WIDTH},
    },
    polish,
};
use dux_scene::{Cmd, Color, DisplayList, ImageCmd, Pixels, Rect, Size, TextureSource};
use dux_services::{icons::IconRequest, qt::path};

use crate::{GLOBAL, global, icon};

pub fn register(e: &Engine) {
    for uri in ["org.kde.kirigami", "org.kde.kirigami.primitives"] {
        e.register(uri, &[], &[("Icon", &ICON)]);
    }
}

class! {
    ICON "Icon": item::ITEM, mod prop {
        state: |_| Rc::new(Icon::default());
        props {
            SOURCE "source": Ty::Var;
            MASK "isMask": Ty::Bool;
            COLOR "color": Ty::Color => Def::Color(0., 0., 0., 0.);
            ANIMATED "animated": Ty::Bool;
            ROUND "roundToIconSize": Ty::Bool => Def::Bool(true);
            FALLBACK "fallback": Ty::String => Def::Str("unknown");
            PLACEHOLDER "placeholder": Ty::String => Def::Str("image-png");
            VALID "valid": Ty::Bool, flag::READONLY;
            STATUS "status": Ty::Enum("Status"), flag::READONLY;
            PW "paintedWidth": Ty::Real, flag::READONLY;
            PH "paintedHeight": Ty::Real, flag::READONLY;
        }
        enums { "Status" { Null=0, Ready=1, Loading=2, Error=3 } }
    }
}
use prop::*;

impl image::ImageProvider for icon::Icons {
    fn request(&self, id: &str, size: Size, scale: f64, done: image::ImageReply) {
        let (w, h, factor) = icon::target(size, scale);
        let pixels = self.draw(&IconRequest { icon: id.into(), ..Default::default() }, w, h, factor);
        done(pixels.map(image::ImageData::Pixels).ok_or_else(|| "Icon not found".into()));
    }
}

#[derive(Default)]
struct Icon {
    request: Cell<u64>,
    current: RefCell<Option<Rc<Pixels>>>,
    fade: RefCell<Option<Fade>>,
    theme: Cell<Option<(WeakObj, u64, u64)>>,
}

struct Fade {
    previous: Rc<Pixels>,
    start: Instant,
    _frames: clock::Subscription,
}

const DURATION: Duration = Duration::from_millis(150);

fn state(o: &Obj) -> &Icon {
    o.state().unwrap()
}

fn source(o: &Obj) -> Rc<str> {
    let value = o.get(SOURCE);
    if value.is_nullish() { "".into() } else { value.text() }
}

fn side(o: &Obj) -> f64 {
    let size = o.num(WIDTH).min(o.num(HEIGHT)).max(0.);
    if !o.flag(ROUND) || size >= 64. {
        return size;
    }
    [48., 32., 22., 16.].into_iter().find(|&step| step <= size).unwrap_or(size)
}

fn invalidate(o: &Obj) {
    let icon = state(o);
    icon.request.set(icon.request.get().wrapping_add(1));
    polish::request(o);
}

impl Native for Icon {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Draw);
        item::set_implicit_size(o, 32., 32.);
    }

    fn complete(&self, o: &Obj) {
        let engine = o.engine();
        if let Ok(g) = engine.singleton(&engine.native_type(&GLOBAL)) {
            let watch = |slot| {
                let weak = o.downgrade();
                g.on(SigId::changed(slot), move |_, _| {
                    if let Some(o) = weak.upgrade() {
                        invalidate(&o)
                    }
                })
            };
            self.theme.set(Some((g.downgrade(), watch(global::THEME), watch(global::INDEX))));
        }
        invalidate(o);
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        match slot {
            SOURCE => {
                invalidate(o);
                let valid = !source(o).is_empty();
                o.set_together(&[(VALID, valid.into()), (STATUS, (if valid { 2 } else { 0 }).into())]);
            }
            COLOR if o.flag(MASK) => item::update(o),
            WIDTH | HEIGHT | ROUND | MASK | FALLBACK | PLACEHOLDER => invalidate(o),
            ANIMATED if !o.flag(ANIMATED) => {
                self.fade.take();
                item::update(o);
            }
            _ => {}
        }
    }

    fn leaving(&self, _: &Obj) {
        self.fade.take();
        if let Some((g, a, b)) = self.theme.take()
            && let Some(g) = g.upgrade()
        {
            g.disconnect(a);
            g.disconnect(b);
        }
    }
}

fn url(name: &str) -> String {
    if let Some(local) = name.strip_prefix("file://").filter(|path| path.starts_with('/') || path::is_absolute(path)) {
        let decoded = path::unescape(local.as_bytes());
        let local = String::from_utf8_lossy(&decoded);
        #[cfg(windows)]
        let local = local.strip_prefix('/').filter(|s| path::is_absolute(s)).unwrap_or(&local);
        return format!("image://kirigami/{local}");
    }
    if name.contains("://") || name.starts_with("qrc:") || name.starts_with("data:") {
        return name.to_owned();
    }
    format!("image://kirigami/{name}")
}

fn load(o: &Obj, request: u64, size: Size, name: &str, fallback: bool) {
    image::picture(o, &url(name), size, move |o, result| {
        if request != state(o).request.get() {
            return;
        }
        if result.is_err() && !fallback {
            let next = o.string(FALLBACK);
            if !next.is_empty() && next != source(o) {
                return load(o, request, size, &next, true);
            }
        }
        let status = if fallback || result.is_err() { 3 } else { 1 };
        show(o, result.ok(), status);
    });
}

fn show(o: &Obj, pixels: Option<Arc<Pixels>>, status: i32) {
    let icon = state(o);
    let mut size = Size::default();
    let next = pixels.map(|p| {
        let scale = side(o) / f64::from(p.width.max(p.height).max(1));
        size = Size::new(f64::from(p.width) * scale, f64::from(p.height) * scale);
        let mut rgba = p.rgba.clone();
        if o.flag(MASK) {
            for pixel in rgba.as_chunks_mut::<4>().0 {
                let alpha = pixel[3];
                pixel.fill(alpha);
            }
        }
        Rc::new(Pixels { width: p.width, height: p.height, rgba })
    });
    icon.fade.take();
    let loaded = next.is_some();
    if let Some(previous) = icon.current.replace(next)
        && loaded
        && o.flag(ANIMATED)
        && o.num(STATUS) == 2.
        && status != 2
    {
        let weak = o.downgrade();
        let start = clock::now(o.engine());
        let frames = clock::subscribe_due(
            o.engine(),
            move |now| {
                if let Some(o) = weak.upgrade() {
                    if now >= start + DURATION {
                        state(&o).fade.take();
                    }
                    item::update(&o);
                }
            },
            move |_| Some(start + DURATION),
        );
        icon.fade.replace(Some(Fade { previous, start, _frames: frames }));
    }
    item::update(o);
    o.set_together(&[(PW, size.w.into()), (PH, size.h.into()), (STATUS, status.into())]);
}

struct Draw;
impl item::Visual for Draw {
    fn polish(&self, o: &Obj) {
        let name = source(o);
        let side = side(o);
        if name.is_empty() || side <= 0. {
            return show(o, None, 0);
        }
        // A hidden item can still supply a texture to a ShaderEffectSource.
        let size = Size::new(side, side);
        let request = state(o).request.get();
        load(o, request, size, &name, false);
        if state(o).current.borrow().is_none()
            && o.num(STATUS) == 2.
            && (name.starts_with("http:") || name.starts_with("https:") || name.starts_with("image://"))
            && !o.string(PLACEHOLDER).is_empty()
        {
            image::picture(o, &url(&o.string(PLACEHOLDER)), size, move |o, result| {
                if request == state(o).request.get()
                    && o.num(STATUS) == 2.
                    && let Ok(p) = result
                {
                    show(o, Some(p), 2);
                }
            });
        }
    }

    fn paint(&self, o: &Obj, list: &mut DisplayList) {
        let icon = state(o);
        let Some(current) = icon.current.borrow().clone() else { return };
        let tint = if o.flag(MASK) {
            o.get(COLOR)
                .as_color()
                .filter(|c| c.a > 0.)
                .or_else(|| o.obj(item::item::PALETTE)?.get_named("text")?.as_color())
                .unwrap_or(Color::BLACK)
        } else {
            Color::WHITE
        };
        let mut draw = |p: Rc<Pixels>, opacity| {
            let (w, h) = (f64::from(p.width), f64::from(p.height));
            let scale = side(o) / w.max(h).max(1.);
            let (width, height) = (w * scale, h * scale);
            list.cmds.push(Cmd::from(ImageCmd {
                source: TextureSource::Pixels(p),
                src: Rect::new(0., 0., w, h),
                dst: Rect::new((o.num(WIDTH) - width) / 2., (o.num(HEIGHT) - height) / 2., width, height),
                radii: [0.; 4],
                sampling: Default::default(),
                tint: tint.with_opacity(opacity),
            }));
        };
        let mut amount = 1.;
        if let Some(fade) = icon.fade.borrow().as_ref() {
            amount = (clock::now(o.engine()).saturating_duration_since(fade.start).as_secs_f32()
                / DURATION.as_secs_f32())
            .min(1.);
            draw(fade.previous.clone(), 1. - amount);
        }
        draw(current, amount);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_quick::item::Visual;

    fn svg(dir: &tempfile::TempDir, name: &str) -> String {
        let file = dir.path().join(name);
        std::fs::write(&file, r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="red" fill-opacity=".5"/></svg>"#).unwrap();
        file.to_str().unwrap().replace('\\', "/")
    }

    fn wait(o: &Obj, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(5), "icon status {}", o.num(STATUS));
            o.engine().poll();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn icon_defaults_and_size_steps() {
        let o = crate::tests::qml("import org.kde.kirigami as K\nK.Icon {property int ready: K.Icon.Ready}");
        assert_eq!(o.get_named("ready").unwrap().number(), 1.);
        assert_eq!((o.num(WIDTH), o.num(HEIGHT)), (32., 32.));
        assert!(!o.flag(VALID) && !o.flag(MASK) && !o.flag(ANIMATED));
        assert_eq!(&*o.string(FALLBACK), "unknown");
        o.set(HEIGHT, 100.);
        for (w, rounded) in [(10., 10.), (20., 16.), (26., 22.), (47., 32.), (60., 48.), (75., 75.)] {
            o.set(WIDTH, w);
            assert_eq!(side(&o), rounded);
        }
        o.destroy();
    }

    #[test]
    fn masks_preserve_coverage_and_fit_the_item() {
        let dir = tempfile::tempdir().unwrap();
        let file = svg(&dir, "two words.svg");
        let o = crate::tests::qml(
            r#"import org.kde.kirigami as K
            K.Icon { implicitWidth: 26; implicitHeight: 37; isMask: true; color: "blue"; roundToIconSize: false }"#,
        );
        o.set(SOURCE, format!("file://{}", file.replace(' ', "%20")));
        assert!(o.flag(VALID));
        polish::run(&o);
        wait(&o, || o.num(STATUS) == 1.);
        assert_eq!((o.num(PW), o.num(PH)), (26., 13.));
        let mut list = DisplayList::default();
        Draw.paint(&o, &mut list);
        let [Cmd::Image(cmd)] = &list.cmds[..] else { panic!() };
        assert_eq!(cmd.dst, Rect::new(0., 12., 26., 13.));
        assert_eq!(cmd.tint, Color::from_rgb(255));
        let TextureSource::Pixels(p) = &cmd.source else { panic!() };
        assert_eq!(&p.rgba[..4], &[128; 4]);
        o.destroy();
    }

    #[test]
    fn unmasked_theme_icons_keep_their_colors() {
        let dir = tempfile::tempdir().unwrap();
        let theme = dir.path().join("icons/sample");
        std::fs::create_dir_all(theme.join("32x32")).unwrap();
        std::fs::write(theme.join("index.theme"), "[Icon Theme]\nDirectories=32x32\n[32x32]\nSize=32\n").unwrap();
        std::fs::write(
            theme.join("32x32/drawer.svg"),
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32">
            <style id="current-color-scheme">.ColorScheme-Text { color:#ff0000; }</style>
            <rect class="ColorScheme-Text" width="32" height="32" fill="currentColor"/></svg>"##,
        )
        .unwrap();
        let o = crate::tests::qml(
            r#"import org.kde.kirigami.primitives as K
            K.Icon { source: "drawer"; color: "blue" }"#,
        );
        let root = dir.path().to_str().unwrap();
        let env = crate::Env::default().with("HOME", root).with("USERPROFILE", root).with("XDG_DATA_DIRS", root);
        icon::install(o.engine(), &env, "sample", None);
        polish::run(&o);
        wait(&o, || o.num(STATUS) != 2.);
        assert_eq!(o.num(STATUS), 1.);
        assert_eq!(&state(&o).current.borrow().as_ref().unwrap().rgba[..4], &[255, 0, 0, 255]);
        let request = state(&o).request.get();
        o.set(COLOR, Color::BLACK);
        assert_eq!(state(&o).request.get(), request);
        o.destroy();
    }

    #[test]
    fn hidden_icon_can_supply_an_effect() {
        let dir = tempfile::tempdir().unwrap();
        let file = svg(&dir, "image.svg");
        let o = crate::tests::qml(&format!(
            r#"import org.kde.kirigami as K
            K.Icon {{ visible: false; source: Quickshell.iconPath("{file}", "image-missing") }}"#
        ));
        polish::run(&o);
        wait(&o, || o.num(STATUS) == 1.);
        assert_eq!((o.num(PW), o.num(PH)), (32., 16.));
        o.destroy();
    }

    #[test]
    fn fallback_and_source_changes() {
        let dir = tempfile::tempdir().unwrap();
        let file = svg(&dir, "found.svg");
        let o = crate::tests::qml("import org.kde.kirigami as K\nK.Icon { animated: true }");
        o.set(FALLBACK, file.clone());
        o.set(SOURCE, format!("{file}.lost"));
        polish::run(&o);
        wait(&o, || o.num(STATUS) == 3.);
        assert_eq!((o.num(PW), o.num(PH)), (32., 16.));
        assert_eq!(&state(&o).current.borrow().as_ref().unwrap().rgba[..4], &[128, 0, 0, 128]);
        o.set(SOURCE, file);
        polish::run(&o);
        wait(&o, || o.num(STATUS) == 1.);
        assert!(state(&o).fade.borrow().is_some());
        clock::tick(o.engine(), Instant::now() + DURATION);
        assert!(state(&o).fade.borrow().is_none());
        o.set(SOURCE, "");
        polish::run(&o);
        assert!(!o.flag(VALID) && state(&o).current.borrow().is_none());
        o.destroy();
    }
}
