//! For tests: a scene without a window that shows one QML text.
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use dux_engine::{Engine, Error, Obj, Source};
use dux_quick::{host::Host, item, scene::Scene};
use dux_rune::{Offscreen, headless::Desktop};
use dux_scene::{GraphicsApi, Size};

struct Sample(&'static str);

impl Source for Sample {
    fn unit(&self, url: &str) -> Result<Arc<dux_qml::unit::Unit>, Vec<Error>> {
        Ok(Arc::new(dux_qml::compile(url, self.0).unwrap()))
    }
}

pub fn show(qml: &'static str, size: Size, register: fn(&Engine)) -> (Engine, Scene, Obj) {
    let engine = Engine::new(Sample(qml));
    let desktop = Desktop::with_renderer(Offscreen::default().text(), 1., GraphicsApi::Unknown);
    engine.provide(Rc::new(Host::new(desktop)));
    dux_quick::register(&engine);
    register(&engine);
    let scene = Scene::new(&engine);
    scene.set_size(size);
    scene.set_visibility(2);
    let root = engine.create("file:///Sample.qml").unwrap();
    item::set_parent_item(&root, Some(scene.content()));
    scene.frame(Instant::now());
    (engine, scene, root)
}
