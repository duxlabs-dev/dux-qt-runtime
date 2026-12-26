pub use dux_rune::headless::{Desktop, Headless};

#[test]
fn application_events() {
    use dux_engine::{
        Engine, Value,
        qt_api::{self, application as app},
    };
    use dux_quick::host::Host;
    use dux_scene::{AppEvent, ApplicationState};
    use std::rc::Rc;
    let e = Engine::new(crate::files::Files(None));
    let mut host = Host::new(Desktop::new(&crate::root().join("fonts")));
    host.application.name = "test".into();
    host.application.organization = "org".into();
    host.application.right_to_left = Some(true);
    let host = Rc::new(host);
    e.provide(host.clone());
    dux_quick::register(&e);
    let a = qt_api::application(&e);
    assert_eq!(a.string(app::DISPLAY_NAME).as_ref(), "test");
    assert_eq!(a.string(app::ORGANIZATION).as_ref(), "org");
    assert_eq!(a.num(app::LAYOUT_DIRECTION), 1.);
    let first = || {
        let Value::Array(values) = a.get(app::SCREENS) else { panic!("no displays") };
        values[0].as_object().unwrap()
    };
    let display = first();
    host.tell(&AppEvent::ScreensChanged);
    assert!(first() == display);
    host.tell(&AppEvent::ApplicationStateChanged(ApplicationState::Active));
    assert!(a.flag(app::ACTIVE));
    host.tell(&AppEvent::ApplicationStateChanged(ApplicationState::Hidden));
    assert!(!a.flag(app::ACTIVE));
    assert_eq!(a.num(app::STATE), 1.);
    e.shut_down();
}

#[test]
fn a_listener_goes_with_its_object() {
    use dux_engine::{Engine, Obj, builtin::QT_OBJECT};
    use dux_quick::host::Host;
    use dux_scene::AppEvent;
    use std::{cell::Cell, rc::Rc};

    let e = Engine::new(crate::files::Files(None));
    let host = Host::new(Desktop::new(&crate::root().join("fonts")));
    let heard = Rc::new(Cell::new(0));
    let object = Obj::of(&e, &QT_OBJECT);
    let hears = heard.clone();
    host.on_event_of(&object, move |_, _| hears.set(hears.get() + 1));
    host.tell(&AppEvent::ScreensChanged);
    assert_eq!((heard.get(), Rc::strong_count(&heard)), (1, 2));
    object.destroy();
    host.tell(&AppEvent::ScreensChanged);
    assert_eq!((heard.get(), Rc::strong_count(&heard)), (1, 1));
    e.shut_down();
}
