//! Translate platform snapshots into live QML properties. A connected display keeps its object.
use std::rc::Rc;

use dux_engine::{
    Engine, Obj, Value,
    qt_api::{self, application as app},
};
use dux_scene::AppEvent;

use crate::host::Host;
use crate::screens;

fn all_screens(a: &Obj) -> Value {
    screens::objects(a.engine()).into_iter().map(Value::Object).collect::<Vec<_>>().into()
}

// On macOS the desktop only answers once the system has let the process in, which a start needn't wait for.
fn publish_screens(a: &Obj) {
    let weak = a.downgrade();
    a.delay(app::SCREENS, move || {
        if let Some(a) = weak.upgrade() {
            a.set_quiet(app::SCREENS, all_screens(&a));
        }
    });
}

pub fn register(e: &Engine) {
    let a = qt_api::application(e);
    let Some(host) = e.provided::<Host>() else {
        return;
    };
    let p = &host.platform;
    qt_api::platform_info(e).set(qt_api::platform::PLUGIN, p.plugin_name());
    qt_api::update(e);
    let info = &host.application;
    if let Some(rtl) = info.right_to_left {
        a.set(app::LAYOUT_DIRECTION, i32::from(rtl));
    }
    if !info.name.is_empty() {
        a.set(app::NAME, info.name.clone());
    }
    if !info.display_name.is_empty() {
        a.set(app::DISPLAY_NAME, info.display_name.clone());
    }
    a.set(app::VERSION, info.version.clone());
    a.set(app::ORGANIZATION, info.organization.clone());
    a.set(app::DOMAIN, info.domain.clone());
    let text = host.text.clone();
    install_font(&a, info.font.clone(), move |font| text.resolve_family(font));
    a.set(app::STATE, p.application_state() as i32);
    a.set(app::MULTIPLE_WINDOWS, p.supports_multiple_windows());
    publish_screens(&a);
    let weak = a.downgrade();
    host.on_event(move |event| {
        let Some(a) = weak.upgrade() else { return };
        match event {
            AppEvent::ApplicationStateChanged(state) => a.set(app::STATE, *state as i32),
            AppEvent::ColorSchemeChanged | AppEvent::HintsChanged => qt_api::update(a.engine()),
            AppEvent::ScreensChanged => {
                a.set(app::SCREENS, all_screens(&a));
                screens::changed(a.engine());
            }
            AppEvent::QuitRequested => a.emit(app::ABOUT_TO_QUIT, &[]),
            _ => {}
        }
    });
}

// Resolving the default family can load the entire system font index.
// A window with no text may never ask for it.
fn install_font(a: &Obj, font: dux_scene::FontSpec, resolve: impl Fn(&dux_scene::FontSpec) -> String + 'static) {
    if !font.families.is_empty() {
        a.set(app::FONT, Value::Font(dux_engine::valuetype::base_font()));
        return;
    }
    let weak = a.downgrade();
    a.delay(app::FONT, move || {
        if let Some(a) = weak.upgrade() {
            let mut font = font.clone();
            font.families.push(resolve(&font).into());
            a.set_quiet(app::FONT, Value::Font(Rc::new(font.into())));
        }
    });
}

#[test]
fn resolve_the_application_family_once_on_first_read() {
    use std::cell::Cell;

    let root = crate::fixture::create("import QtQuick\nItem {}");
    let a = qt_api::application(root.engine());
    let calls = Rc::new(Cell::new(0));
    let seen = calls.clone();
    install_font(&a, dux_scene::FontSpec::default(), move |_| {
        seen.set(seen.get() + 1);
        "Test Family".into()
    });
    let _ = a.get(app::NAME);
    assert_eq!(calls.get(), 0);
    for _ in 0..2 {
        let Value::Font(font) = a.get(app::FONT) else { panic!("no application font") };
        assert_eq!(&*font.spec.families[0], "Test Family");
    }
    assert_eq!(calls.get(), 1);
}
