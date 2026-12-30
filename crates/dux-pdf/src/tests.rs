use crate::{doc, model, page, view};
use dux_engine::{Engine, Error, Obj, Value};
use dux_quick::{image::image_base, item, scene::Scene};
use dux_scene::{InputEvent, Modifiers, Point, ScrollPhase, Size};
use std::sync::Arc;

struct App(String);
impl dux_engine::Source for App {
    fn unit(&self, url: &str) -> Result<Arc<dux_qml::unit::Unit>, Vec<Error>> {
        dux_qml::compile(url, &self.0).map(Arc::new).map_err(|all| all.into_iter().map(Error::from).collect())
    }
}
fn fixture(name: &str) -> String {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance/pdf/fixtures");
    url::Url::from_file_path(folder.canonicalize().unwrap().join(name)).unwrap().into()
}
fn create(qml: &str) -> Obj {
    let e = Engine::new(App(format!("import QtQuick\nimport QtQuick.Pdf\n{qml}")));
    dux_quick::register(&e);
    crate::register(&e);
    e.create("file:///Main.qml").unwrap_or_else(|all| panic!("{all:?}"))
}
fn end(o: Obj) {
    let e = o.engine().clone();
    o.destroy();
    e.shut_down()
}
fn call(o: &Obj, method: &str, arguments: &[Value]) {
    o.engine().invoke(o, method, arguments).unwrap().unwrap();
}
fn load(document: &Obj, name: &str) {
    let source = if name.is_empty() { String::new() } else { fixture(name) };
    document.set(doc::SOURCE, Value::Url(source.as_str().into()))
}
fn shown(view: &Obj) -> Vec<f64> {
    let images = item::children(view).into_iter().filter(|c| c.is_class(&page::PAGE_IMAGE));
    images.map(|i| i.num(image_base::FRAME)).collect()
}

#[test]
fn a_scrolled_single_page_stays() {
    for kind in ["PdfPageView", "PdfScrollablePageView"] {
        let document = format!("PdfDocument {{ source: \"{}\" }}", fixture("sample.pdf"));
        let o = create(&format!("{kind} {{ width: 200; height: 100; document: {document} }}"));
        let scene = Scene::new(o.engine());
        scene.set_size(Size::new(200., 100.));
        scene.set_visibility(2);
        item::set_parent_item(&o, Some(scene.content()));
        assert_eq!(shown(&o), [0.]);
        assert!(scene.input(&InputEvent::Wheel {
            pos: Point::new(50., 50.),
            angle: Point::new(0., -120.),
            pixels: None,
            inverted: false,
            phase: ScrollPhase::None,
            modifiers: Modifiers::default(),
            time_ms: 1,
        }));
        assert_eq!(shown(&o), [0.], "{kind}");
        end(o);
    }
}

#[test]
fn another_document_starts_over() {
    use view::viewer::{BACK, DOC, FORWARD, PAGE, SCALE};
    let sample = fixture("sample.pdf");
    for (kind, first, second) in [("PdfMultiPageView", 1., 1.), ("PdfPageView", 2., 3.)] {
        let o = create(&format!(
            "{kind} {{ width: 200; height: 100; renderScale: 2; document: PdfDocument {{ source: \"{sample}\" }} }}"
        ));
        assert_eq!(o.num(SCALE), first, "{kind}");
        call(&o, "goToPage", &[1.into()]);
        assert_eq!((o.num(PAGE), o.num(SCALE), o.flag(BACK)), (1., first, true), "{kind}");
        call(&o, "back", &[]);
        assert!(o.flag(FORWARD));
        call(&o, "forward", &[]);
        o.set(SCALE, 3);
        load(&o.obj(DOC).unwrap(), "named.pdf");
        assert_eq!((o.num(PAGE), o.num(SCALE), o.flag(BACK), o.flag(FORWARD)), (0., second, false, false), "{kind}");
        call(&o, "goToPage", &[1.into()]);
        assert_eq!(o.num(SCALE), second, "{kind}");
        end(o);
    }
}

#[test]
fn a_closed_document_tells_nothing() {
    let o = create(&format!("PdfDocument {{ source: \"{}\" }}", fixture("sample.pdf")));
    assert_eq!((&*o.string(doc::TITLE), &*o.string(doc::AUTHOR), o.num(doc::STATUS)), ("Example", "Test", 2.));
    load(&o, "");
    assert_eq!((&*o.string(doc::TITLE), &*o.string(doc::AUTHOR), o.num(doc::STATUS)), ("", "", 0.));
    load(&o, "none.pdf");
    assert_eq!((&*o.string(doc::ERROR), o.num(doc::STATUS)), ("file not found", 4.));
    load(&o, "");
    assert_eq!((&*o.string(doc::ERROR), o.num(doc::STATUS)), ("no error", 0.));
    end(o);
}

#[test]
fn before_the_first_page_is_nothing() {
    let o = create(&format!(
        r#"Item {{
    property PdfDocument d: PdfDocument {{ id: d; source: "{}" }}
    property PdfLinkModel links: PdfLinkModel {{ document: d; page: -1 }}
    property PdfSelection text: PdfSelection {{ document: d; page: -1 }}
}}"#,
        fixture("sample.pdf")
    ));
    let own = |name: &str| o.obj(o.ty().slot(dux_engine::Atom::new(name)).unwrap()).unwrap();
    let count = |o: &Obj| o.as_model().unwrap().count();
    let (links, text) = (own("links"), own("text"));
    assert_eq!(count(&links), 0);
    links.set(model::links::PAGE, 0);
    assert_eq!(count(&links), 1);
    let selected = |page: i32| {
        text.set(page::sel::PAGE, page);
        call(&text, "selectAll", &[]);
        text.string(page::sel::TEXT).to_string()
    };
    assert_eq!([-1, 0].map(selected), ["", "Hello PDF"]);
    end(o);
}

#[test]
fn a_page_fits_the_tighter_side() {
    let document = format!("PdfDocument {{ source: \"{}\" }}", fixture("sample.pdf"));
    let o = create(&format!("PdfMultiPageView {{ document: {document} }}"));
    for (method, width, height, scale) in
        [("scaleToPage", 400., 300., 1.), ("scaleToPage", 100., 600., 0.5), ("scaleToWidth", 400., 300., 2.)]
    {
        call(&o, method, &[width.into(), height.into()]);
        assert_eq!(o.num(view::viewer::SCALE), scale, "{method}({width}, {height})");
    }
    end(o);
}
