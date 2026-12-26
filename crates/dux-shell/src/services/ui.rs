// Ported from src/ui of dux-qt-runtime (LGPL-3.0-only).
use super::*;

pub(super) fn register(e: &Engine) {
    e.register("Quickshell._InternalUi", &[], &[("ReloadPopupInfo", &RELOAD_POPUP_INFO)]);
    if cfg!(windows) {
        // The popup's document takes this one, as it imports this module last.
        e.register("Quickshell._InternalUi", &[], &[("PanelWindow", &crate::panel::AT_EDGE)]);
    }
    e.register_embedded(
        "Quickshell._InternalUi",
        "ReloadPopup",
        "qrc:/qt/qml/Quickshell/_InternalUi/ReloadPopup.qml",
        include_str!("../../qml/ReloadPopup.qml"),
    );
    e.register_embedded(
        "Quickshell._InternalUi",
        "Tooltip",
        "qrc:/qt/qml/Quickshell/_InternalUi/Tooltip.qml",
        include_str!("../../qml/Tooltip.qml"),
    );
}

class! {
    RELOAD_POPUP_INFO "ReloadPopupInfo", mod reload_popup_info {
        qt: "qs::ui::ReloadPopup";
        kind: Kind::Abstract("provided by the service");
        props {
            INSTANCE_ID "instanceId": Ty::String, flag::READONLY;
            FAILED "failed": Ty::Bool, flag::READONLY;
            ERROR_STRING "errorString": Ty::String, flag::READONLY;
        }
        methods {
            "closed" => reload_popup_info_closed;
        }
    }
}
fn reload_popup_info_closed(o: &Obj, _: &[Value]) -> ResultValue {
    if let Some(popup) = o.parent() {
        popup.destroy_later()
    }
    Ok(Value::Undefined)
}

#[derive(Default)]
struct Popup(RefCell<Option<dux_engine::WeakObj>>);

pub(super) fn popup(e: &Engine, id: &str, error: Option<&str>) -> Result<Obj, Vec<Error>> {
    use dux_engine::{Atom, Making, Recipe};
    let active = e.provided_or(Popup::default);
    if let Some(previous) = active.0.take().and_then(|w| w.upgrade()) {
        previous.destroy_later()
    }
    let ty = e.load("qrc:/qt/qml/Quickshell/_InternalUi/ReloadPopup.qml")?;
    let mut making = Making::start(e, &Recipe::Type(ty), None, None, None).map_err(|e| vec![e])?;
    let info = child(making.root(), &RELOAD_POPUP_INFO);
    info.set(reload_popup_info::INSTANCE_ID, id);
    info.set(reload_popup_info::FAILED, error.is_some());
    info.set(reload_popup_info::ERROR_STRING, error.unwrap_or_default());
    let slot = making.root().ty().slot(Atom::new("reloadInfo")).unwrap();
    making.init(slot, info.into()).map_err(|e| vec![e])?;
    let popup = making.finish().map_err(|e| vec![e])?;
    let global = e.singleton(&e.native_type(&crate::GLOBAL)).map_err(|e| vec![e])?;
    popup.set_parent(Some(&global));
    active.0.replace(Some(popup.downgrade()));
    Ok(popup)
}

// Its popup is a panel, which macOS has none of.
#[cfg(not(target_os = "macos"))]
#[test]
fn reload_documents() {
    struct Empty;
    impl dux_engine::Source for Empty {
        fn unit(&self, url: &str) -> Result<std::sync::Arc<dux_qml::unit::Unit>, Vec<Error>> {
            Err(vec![Error::new(format!("missing {url}"))])
        }
    }
    let e = Engine::new(Empty);
    dux_quick::register(&e);
    dux_controls::register(&e);
    crate::register(&e);
    e.on_warning(|w| panic!("{w}"));
    let first = popup(&e, "test", None).unwrap();
    let second = popup(&e, "test", Some("bad binding")).unwrap();
    e.poll();
    assert!(first.is_destroyed());
    assert_eq!(second.get_named("errorString").unwrap().text().as_ref(), "bad binding");
    second.destroy();
    e.shut_down();
}
