mod note;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use dux_qt_runtime::App;
use dux_qt_runtime::native::rune::{Color, Cursor, Cx, El, col, el, row, text};
use dux_qt_runtime::native::{Events, FontSpec, QmlView, Theme, color, register_theme, text_style};

#[derive(Default)]
struct Palette {
    accent: Color,
    ink: Color,
    surface: Color,
    muted: Color,
}

#[derive(QmlView)]
#[qml(snapshot_button, signal fn advanced())]
struct ProgressPill {
    count: i32,
    #[qml(theme)]
    theme: Rc<Theme<Palette>>,
    #[qml(events)]
    events: Events,
}

impl ProgressPill {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let button = row()
            .key("step")
            .size(128., 36.)
            .radius(18.)
            .center()
            .gap(8.)
            .fill(self.theme.tokens.accent)
            .child(el().size(8., 8.).radius(4.).fill(self.theme.tokens.ink))
            .child(text(format!("{} of 5", self.count)).font(self.theme.body).color(self.theme.tokens.ink))
            .role("button")
            .focusable(true)
            .cursor(Cursor::Pointer)
            .on_press(|s: &mut Self| s.advanced());
        row().items_start().child(button)
    }
}

#[derive(QmlView)]
#[qml(snapshot)]
struct ProgressCard {
    count: i32,
    #[qml(theme)]
    theme: Rc<Theme<Palette>>,
}

impl ProgressCard {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let mut steps = row().gap(6.);
        for i in 0..5 {
            let fill = if i < self.count { self.theme.tokens.accent } else { self.theme.tokens.muted };
            steps = steps.child(el().size(44., 10.).radius(5.).fill(fill));
        }
        let title = if self.count == 5 { "Reading goal reached" } else { "Books this month" };
        let card = col()
            .padding(20.)
            .gap(16.)
            .radius(20.)
            .fill(self.theme.tokens.surface)
            .child(
                text(title)
                    .font(dux_qt_runtime::native::rune::TextStyle { size: 18., line_height: 0., ..self.theme.body })
                    .color(self.theme.tokens.accent),
            )
            .child(steps);
        row().items_start().child(card)
    }
}

fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native").canonicalize().unwrap()
}

fn main() {
    let path = directory().join("Main.qml");
    let app = App::new().register(|engine| {
        register_theme(engine, |source, text| {
            let ink = |key| color(source.get_named(key).unwrap().as_color().unwrap());
            let body = text_style(
                text,
                &FontSpec {
                    families: vec![source.get_named("family").unwrap().text()],
                    pixel_size: 15.,
                    weight: 600,
                    ..Default::default()
                },
            );
            Theme {
                body,
                tokens: Palette {
                    accent: ink("accent"),
                    ink: ink("color"),
                    surface: ink("surface"),
                    muted: ink("muted"),
                },
                ..Default::default()
            }
        });
        ProgressPill::register(engine, "Reading");
        ProgressCard::register(engine, "Reading");
        note::register(engine);
    });
    std::process::exit(app.run(path));
}
