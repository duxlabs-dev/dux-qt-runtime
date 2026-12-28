use std::path::PathBuf;
use std::rc::Rc;

use dux_qt_runtime::native::{
    ACTIVE_FOCUS_ON_TAB, Events, FontSpec, ITEM, Layer, LayerSpec, Mount, QmlElement, Size, Theme, View, color,
    engine::{Obj, Slot, Value, class},
    register_theme,
    rune::{Color, Cursor, Cx, El, el, row, text},
    singleton, text_style, theme_for,
};
use dux_qt_runtime::{App, url_of};

class! {
    BAR "ShelfBar": ITEM, mod bar {
        state: |_| Mount::<Bar>::create();
        props {
            LIBRARY "library": Ty::Var;
        }
    }
}

struct Slots {
    search: String,
    plugin: String,
}

#[derive(Default)]
struct Palette {
    paper: Color,
    ink: Color,
    accent: Color,
}

struct Bar {
    search: QmlElement,
    plugin: QmlElement,
    theme: Rc<Theme<Palette>>,
    events: Events,
}

impl View for Bar {
    const THEME: Option<Slot> = Some(bar::LIBRARY);

    fn new(o: &Obj) -> Self {
        let slots = o.engine().provided::<Slots>().unwrap();
        let inputs = [("library", o.get(bar::LIBRARY))];
        Self {
            search: Mount::<Self>::component(o, "filter", &slots.search, &[]).unwrap(),
            plugin: Mount::<Self>::component(o, "goal", &slots.plugin, &inputs).unwrap(),
            theme: theme_for(o, bar::LIBRARY),
            events: Events::default(),
        }
    }

    fn changed(&mut self, o: &Obj, _: Slot) {
        self.theme = theme_for(o, bar::LIBRARY);
    }

    fn window_closed(o: &Obj) {
        o.engine().quit(0);
    }

    fn events(&mut self) -> Events {
        std::mem::take(&mut self.events)
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        let colors = &self.theme.tokens;
        let spine = |height| el().size(5., height).radius(2.).fill(colors.accent);
        let logo = row().items_end().gap(3.).child(spine(18.)).child(spine(24.)).child(spine(21.));
        let title = text("Folio").font(self.theme.body).color(colors.ink);
        let button = row()
            .key("palette")
            .items_center()
            .gap(12.)
            .child(logo)
            .child(title)
            .role("button")
            .label("Switch palette")
            .focusable(true)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .on_press(|bar: &mut Self| {
                bar.events.push(|o| {
                    let Some(library) = o.obj(bar::LIBRARY) else { return };
                    if let Some(Err(error)) = o.engine().invoke(&library, "switchPalette", &[]) {
                        o.engine().warn(&error);
                    }
                })
            });
        row()
            .items_center()
            .justify_between()
            .px(44.)
            .fill(colors.paper)
            .child(button)
            .child(self.search.element())
            .child(self.plugin.element())
    }
}

fn main() {
    let mut args = std::env::args_os().skip(1).peekable();
    let window = args.next_if(|a| a == "--window").is_some();
    let dir = args
        .next()
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/native/shelf"), PathBuf::from)
        .canonicalize()
        .unwrap();
    let library = url_of(&dir.join("Library.qml"));
    let plugin = args.next().map_or_else(|| dir.join("GoalPlugin.qml"), PathBuf::from);
    let slots =
        Rc::new(Slots { search: url_of(&dir.join("Search.qml")), plugin: url_of(&plugin.canonicalize().unwrap()) });
    let app = App::new().register(move |engine| {
        engine.provide(slots.clone());
        register_theme(engine, |source, text| {
            let paint = |name| color(source.get_named(name).unwrap().as_color().unwrap());
            Theme {
                body: text_style(
                    text,
                    &FontSpec {
                        families: vec![source.get_named("family").unwrap().text()],
                        pixel_size: 22.,
                        weight: 700,
                        ..Default::default()
                    },
                ),
                tokens: Palette { paper: paint("paper"), ink: paint("ink"), accent: paint("accent") },
                ..Default::default()
            }
        });
    });
    let make = move |engine: &dux_qt_runtime::native::engine::Engine| {
        let slots = engine.provided::<Slots>().unwrap();
        engine.load(&slots.search)?;
        engine.load(&slots.plugin)?;
        let shared = singleton(engine, &library).map_err(|e| vec![e])?;
        let root = Obj::new(engine, engine.native_type(&BAR), None);
        root.set(bar::LIBRARY, Value::Object(shared));
        root.set(ACTIVE_FOCUS_ON_TAB, true);
        Ok(root)
    };
    if window {
        let app = app.toplevel::<Bar>("folio", "Folio", Size::new(860., 96.), make);
        std::process::exit(app.run(dir.join("Window.qml")));
    }
    let app = app.layer(move |engine, _| {
        let root = make(engine)?;
        let spec = LayerSpec {
            namespace: "folio".into(),
            anchors: 7,
            layer: 2,
            margins: Default::default(),
            exclusive_zone: 76,
            keyboard: 2,
        };
        Layer::new::<Bar>(root, spec, Size::new(0., 76.)).map(Some)
    });
    std::process::exit(app.run(dir.join("Main.qml")));
}
