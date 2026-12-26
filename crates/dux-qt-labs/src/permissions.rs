//! QtCore's permissions. Only macOS has any here, and nothing that can ask it for one: there a request is refused, as by
//! a Qt without its permission plugins. Everywhere else all is granted, as in Qt.
use super::*;
use dux_engine::{Native, Slot, class};

const UNDETERMINED: i32 = 0;
const GRANTED: i32 = 1;
const DENIED: i32 = 2;

class! {
    PERMISSION "Permission": dux_engine::builtin::QT_OBJECT, mod permission {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Permission);
        props { STATUS "status": Ty::Int, flag::READONLY; }
        methods { "request" => |o, _| { request(o); Ok(Value::Undefined) }; }
    }
}
class! {
    BLUETOOTH "BluetoothPermission": PERMISSION, mod bluetooth {
        props { MODES "communicationModes": Ty::Enum("CommunicationMode") => Def::Num(3.); }
        enums { "CommunicationMode" { Access = 1, Advertise = 2, Default = 3 } }
    }
}
class! {
    CALENDAR "CalendarPermission": PERMISSION, mod calendar {
        props { MODE "accessMode": Ty::Enum("AccessMode"); }
        enums { "AccessMode" { ReadOnly = 0, ReadWrite = 1, WriteOnly = 2 } }
    }
}
class! { CAMERA "CameraPermission": PERMISSION, mod camera {} }
class! {
    CONTACTS "ContactsPermission": PERMISSION, mod contacts {
        props { MODE "accessMode": Ty::Enum("AccessMode"); }
        enums { "AccessMode" { ReadOnly = 0, ReadWrite = 1 } }
    }
}
class! {
    LOCATION "LocationPermission": PERMISSION, mod location {
        props { AVAILABILITY "availability": Ty::Enum("Availability"); ACCURACY "accuracy": Ty::Enum("Accuracy"); }
        enums { "Accuracy" { Approximate = 0, Precise = 1 } "Availability" { WhenInUse = 0, Always = 1 } }
    }
}
class! { MICROPHONE "MicrophonePermission": PERMISSION, mod microphone {} }

struct Permission;
impl Native for Permission {
    fn begin(&self, o: &Obj) {
        o.set_quiet(permission::STATUS, if cfg!(target_os = "macos") { UNDETERMINED } else { GRANTED });
    }

    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if o.is_class(&BLUETOOTH) && s == bluetooth::MODES && v.number() == 0. {
            o.warn("trying to set an invalid empty mode. Falling back to CommunicationMode::Default.");
            return Some(3.into());
        }
        Some(v)
    }
}

fn request(o: &Obj) {
    if o.num(permission::STATUS) == f64::from(UNDETERMINED) {
        o.warn("this program can't ask the system for permissions");
        o.set(permission::STATUS, DENIED);
    }
}

pub fn register(e: &Engine) {
    let types = [
        ("BluetoothPermission", &BLUETOOTH),
        ("CalendarPermission", &CALENDAR),
        ("CameraPermission", &CAMERA),
        ("ContactsPermission", &CONTACTS),
        ("LocationPermission", &LOCATION),
        ("MicrophonePermission", &MICROPHONE),
    ];
    e.register("QtCore", &["QtQml"], &types);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As recorded from Qt but for the answer, which on macOS would come from a dialog of the system.
    #[test]
    fn a_request_is_answered_once() {
        let e = Engine::new(super::super::tests::Document(
            "import QtQml
            import QtCore
            LocationPermission {
                property int told
                onStatusChanged: told++
                property bool same: accuracy === LocationPermission.Approximate && availability === LocationPermission.WhenInUse
                Component.onCompleted: { request(); request() }
            }",
        ));
        register(&e);
        let warnings = Rc::new(std::cell::Cell::new(0));
        let count = warnings.clone();
        e.on_warning(move |_| count.set(count.get() + 1));
        let o = e.create("file:///Main.qml").unwrap();
        let mac = i32::from(cfg!(target_os = "macos"));
        assert!(o.get_named("same").unwrap().truthy());
        assert_eq!(o.num(permission::STATUS), f64::from(if mac == 1 { DENIED } else { GRANTED }));
        assert_eq!(o.get_named("told").unwrap().number(), f64::from(mac));
        assert_eq!(warnings.get(), mac);
    }
}
