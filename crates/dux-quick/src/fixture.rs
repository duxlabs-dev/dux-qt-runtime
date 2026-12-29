use dux_engine::{Engine, Error, Source};
use std::sync::Arc;

#[path = "../../dux-engine/tests/common/mod.rs"]
mod common;
pub use common::Root;

struct Case(std::borrow::Cow<'static, str>);
impl Source for Case {
    fn unit(&self, url: &str) -> Result<Arc<dux_qml::unit::Unit>, Vec<Error>> {
        Ok(Arc::new(dux_qml::compile(url, &self.0).unwrap()))
    }
}

pub fn create(qml: impl Into<std::borrow::Cow<'static, str>>) -> Root {
    let e = Engine::new(Case(qml.into()));
    crate::register(&e);
    e.on_warning(|w| panic!("{w}"));
    Root(e.create("file:///Case.qml").unwrap())
}

#[test]
fn a_timer_knows_its_parent() {
    let o = create(
        "import QtQuick
Item {
        property Item seen: inner.found
        property bool found: seen === inner
        Item {
            id: inner
            property Item found
            Timer { Component.onCompleted: inner.found = parent }
        }
    }",
    );
    assert!(o.get_named("found").unwrap().truthy());
}
