// Ported from src/bluetooth of dux-qt-runtime (LGPL-3.0-only).
use super::*;

pub(super) fn register(e: &Engine) {
    e.register(
        "Quickshell.Bluetooth",
        &[],
        &[
            ("BluetoothAdapterState", &BLUETOOTH_ADAPTER_STATE),
            ("BluetoothAdapter", &BLUETOOTH_ADAPTER),
            ("Bluetooth", &BLUETOOTH),
            ("BluetoothDeviceState", &BLUETOOTH_DEVICE_STATE),
            ("BluetoothDevice", &BLUETOOTH_DEVICE),
        ],
    );
}

class! {
    BLUETOOTH_ADAPTER_STATE "BluetoothAdapterState", mod bluetooth_adapter_state {
        qt: "qs::bluetooth::BluetoothAdapterState";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Disabled",
                1 => "Enabled",
                2 => "Enabling",
                3 => "Disabling",
                4 => "Blocked",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Disabled = 0,
                Enabled = 1,
                Enabling = 2,
                Disabling = 3,
                Blocked = 4,
            }
        }
    }
}

class! {
    BLUETOOTH_ADAPTER "BluetoothAdapter", mod bluetooth_adapter {
        qt: "qs::bluetooth::BluetoothAdapter";
        kind: Kind::Abstract("provided by the service");
        state: |_| Rc::new(Adapter);
        props {
            NAME "name": Ty::String, flag::READONLY;
            ENABLED "enabled": Ty::Bool;
            STATE "state": Ty::Enum("Enum"), flag::READONLY;
            DISCOVERABLE "discoverable": Ty::Bool;
            DISCOVERABLE_TIMEOUT "discoverableTimeout": Ty::Int;
            DISCOVERING "discovering": Ty::Bool;
            PAIRABLE "pairable": Ty::Bool;
            PAIRABLE_TIMEOUT "pairableTimeout": Ty::Int;
            DEVICES "devices": Ty::Object("ObjectModel"), flag::READONLY;
            ADAPTER_ID "adapterId": Ty::String, flag::READONLY;
            DBUS_PATH "dbusPath": Ty::String, flag::READONLY;
        }
    }
}

class! {
    BLUETOOTH "Bluetooth", mod manager {
        qt: "qs::bluetooth::BluezQml";
        kind: Kind::Singleton;
        state: |_| Rc::new(Root);
        props {
            DEFAULT_ADAPTER "defaultAdapter": Ty::Object("BluetoothAdapter"), flag::READONLY;
            ADAPTERS "adapters": Ty::Object("ObjectModel"), flag::READONLY;
            DEVICES "devices": Ty::Object("ObjectModel"), flag::READONLY;
        }
    }
}

class! {
    BLUETOOTH_DEVICE_STATE "BluetoothDeviceState", mod bluetooth_device_state {
        qt: "qs::bluetooth::BluetoothDeviceState";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Disconnected",
                1 => "Connected",
                2 => "Disconnecting",
                3 => "Connecting",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Disconnected = 0,
                Connected = 1,
                Disconnecting = 2,
                Connecting = 3,
            }
        }
    }
}

class! {
    BLUETOOTH_DEVICE "BluetoothDevice", mod bluetooth_device {
        qt: "qs::bluetooth::BluetoothDevice";
        kind: Kind::Abstract("provided by the service");
        state: |_| Rc::new(Device::default());
        props {
            ADDRESS "address": Ty::String, flag::READONLY;
            NAME "name": Ty::String;
            DEVICE_NAME "deviceName": Ty::String, flag::READONLY;
            ICON "icon": Ty::String, flag::READONLY;
            STATE "state": Ty::Enum("Enum"), flag::READONLY;
            CONNECTED "connected": Ty::Bool;
            PAIRED "paired": Ty::Bool, flag::READONLY;
            BONDED "bonded": Ty::Bool, flag::READONLY;
            PAIRING "pairing": Ty::Bool, flag::READONLY;
            TRUSTED "trusted": Ty::Bool;
            BLOCKED "blocked": Ty::Bool;
            WAKE_ALLOWED "wakeAllowed": Ty::Bool;
            BATTERY_AVAILABLE "batteryAvailable": Ty::Bool, flag::READONLY;
            BATTERY "battery": Ty::Real, flag::READONLY;
            ADAPTER "adapter": Ty::Object("BluetoothAdapter"), flag::READONLY;
            DBUS_PATH "dbusPath": Ty::String, flag::READONLY;
        }
        methods {
            "connect" => |o, a| command!(o, a, dux_services::bluetooth::Bluetooth, |s| {
                s.connect(&o.string(bluetooth_device::DBUS_PATH));
            });
            "disconnect" => |o, a| command!(o, a, dux_services::bluetooth::Bluetooth, |s| {
                s.disconnect(&o.string(bluetooth_device::DBUS_PATH));
            });
            "pair" => |o, a| command!(o, a, dux_services::bluetooth::Bluetooth, |s| {
                s.pair(&o.string(bluetooth_device::DBUS_PATH));
            });
            "cancelPair" => |o, a| command!(o, a, dux_services::bluetooth::Bluetooth, |s| {
                s.cancel_pair(&o.string(bluetooth_device::DBUS_PATH));
            });
            "forget" => |o, a| command!(o, a, dux_services::bluetooth::Bluetooth, |s| {
                s.forget(&o.string(bluetooth_device::DBUS_PATH));
            });
        }
    }
}
struct Root;
impl Native for Root {
    fn begin(&self, o: &Obj) {
        model(o, manager::ADAPTERS);
        model(o, manager::DEVICES);
        #[cfg(target_os = "linux")]
        {
            use dux_services::bluetooth::Bluetooth;
            let (env, log) = environment(o);
            listen!(o, Bluetooth, Rc::new(Bluetooth::start(&env, &log, o.engine().waker())), linux::event);
        }
    }
}
struct Adapter;
impl Native for Adapter {
    fn begin(&self, o: &Obj) {
        model(o, bluetooth_adapter::DEVICES)
    }
    #[cfg(target_os = "linux")]
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        use bluetooth_adapter::*;
        if slot == DEVICES {
            return Some(v);
        }
        let s = o.engine().provided::<dux_services::bluetooth::Bluetooth>()?;
        let path = o.string(DBUS_PATH);
        match slot {
            ENABLED => s.set_enabled(&path, v.truthy()),
            DISCOVERABLE => s.set_discoverable(&path, v.truthy()),
            DISCOVERING => s.set_discovering(&path, v.truthy()),
            DISCOVERABLE_TIMEOUT => s.set_discoverable_timeout(&path, v.number() as u32),
            PAIRABLE => s.set_pairable(&path, v.truthy()),
            PAIRABLE_TIMEOUT => s.set_pairable_timeout(&path, v.number() as u32),
            _ => return Some(v),
        }
        None
    }
}
#[derive(Default)]
struct Device {
    #[cfg(target_os = "linux")]
    adapter: RefCell<String>,
}
impl Native for Device {
    #[cfg(target_os = "linux")]
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        use bluetooth_device::*;
        let s = o.engine().provided::<dux_services::bluetooth::Bluetooth>()?;
        let path = o.string(DBUS_PATH);
        match slot {
            NAME => s.set_name(&path, &v.to_string()),
            CONNECTED => s.set_connected(&path, v.truthy()),
            TRUSTED => s.set_trusted(&path, v.truthy()),
            BLOCKED => s.set_blocked(&path, v.truthy()),
            WAKE_ALLOWED => s.set_wake_allowed(&path, v.truthy()),
            _ => return Some(v),
        }
        None
    }
}
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use dux_services::bluetooth as api;
    #[derive(Default)]
    struct Bluez(Objects<String>);
    fn set_adapter(d: &Obj, path: String) {
        d.state::<Device>().unwrap().adapter.replace(path.clone());
        if let Some(old) = d.get(bluetooth_device::ADAPTER).as_object() {
            remove(&old, bluetooth_adapter::DEVICES, d)
        }
        if let Some(a) = d.engine().provided_or(Bluez::default).0.get(&path) {
            publish(d, bluetooth_device::ADAPTER, a.clone());
            append(&a, bluetooth_adapter::DEVICES, d);
        } else {
            publish(d, bluetooth_device::ADAPTER, Value::Null)
        }
    }
    pub(super) fn event(o: &Obj, event: api::BluetoothEvent) {
        use api::BluetoothEvent::*;
        use manager::*;
        let objects = o.engine().provided_or(Bluez::default);
        let index = &objects.0;
        match event {
            AdapterAdded(path, data) => {
                let a = child(o, &BLUETOOTH_ADAPTER);
                publish(&a, bluetooth_adapter::ADAPTER_ID, path.rsplit('/').next().unwrap_or_default());
                publish(&a, bluetooth_adapter::DBUS_PATH, Value::str(&path));
                index.insert(path.clone(), &a);
                fill_bluetooth_adapter(&a, data);
                append(o, ADAPTERS, &a);
                // BlueZ can announce a device before its adapter.
                for d in rows(o, DEVICES) {
                    if *d.state::<Device>().unwrap().adapter.borrow() == path {
                        set_adapter(&d, path.clone())
                    }
                }
            }
            AdapterRemoved(path) => {
                if let Some(a) = index.take(&path) {
                    for d in rows(&a, bluetooth_adapter::DEVICES) {
                        set_adapter(&d, path.clone())
                    }
                    remove(o, ADAPTERS, &a);
                    a.destroy()
                }
            }
            AdapterChanged(path, c) => {
                if let Some(a) = index.get(&path) {
                    change_bluetooth_adapter(&a, c)
                }
            }
            DefaultAdapterChanged(path) => {
                o.set(DEFAULT_ADAPTER, path.and_then(|p| index.get(&p)).map_or(Value::Null, Value::from))
            }
            DeviceAdded(path, data) => {
                let d = child(o, &BLUETOOTH_DEVICE);
                publish(&d, bluetooth_device::DBUS_PATH, Value::str(&path));
                index.insert(path, &d);
                fill_bluetooth_device(&d, *data);
                append(o, DEVICES, &d)
            }
            DeviceRemoved(path) => {
                if let Some(d) = index.take(&path) {
                    if let Some(a) = d.get(bluetooth_device::ADAPTER).as_object() {
                        remove(&a, bluetooth_adapter::DEVICES, &d)
                    }
                    remove(o, DEVICES, &d);
                    d.destroy()
                }
            }
            DeviceChanged(path, c) => {
                if let Some(d) = index.get(&path) {
                    change_bluetooth_device(&d, c)
                }
            }
        }
    }
    projection! { fill_bluetooth_adapter, change_bluetooth_adapter, Adapter, AdapterChange, |o, v| {
        name / Name => publish(o, bluetooth_adapter::NAME, v);
        enabled / Enabled => publish(o, bluetooth_adapter::ENABLED, v);
        state / State => publish(o, bluetooth_adapter::STATE, v as i32);
        discoverable / Discoverable => publish(o, bluetooth_adapter::DISCOVERABLE, v);
        discoverable_timeout / DiscoverableTimeout => publish(o, bluetooth_adapter::DISCOVERABLE_TIMEOUT, v);
        discovering / Discovering => publish(o, bluetooth_adapter::DISCOVERING, v);
        pairable / Pairable => publish(o, bluetooth_adapter::PAIRABLE, v);
        pairable_timeout / PairableTimeout => publish(o, bluetooth_adapter::PAIRABLE_TIMEOUT, v);
    }}
    projection! { fill_bluetooth_device, change_bluetooth_device, Device, DeviceChange, |o, v| {
        address / Address => publish(o, bluetooth_device::ADDRESS, v);
        device_name / DeviceName => publish(o, bluetooth_device::DEVICE_NAME, v);
        name / Name => publish(o, bluetooth_device::NAME, v);
        icon / Icon => publish(o, bluetooth_device::ICON, v);
        connected / Connected => publish(o, bluetooth_device::CONNECTED, v);
        state / State => publish(o, bluetooth_device::STATE, v as i32);
        paired / Paired => publish(o, bluetooth_device::PAIRED, v);
        bonded / Bonded => publish(o, bluetooth_device::BONDED, v);
        pairing / Pairing => publish(o, bluetooth_device::PAIRING, v);
        trusted / Trusted => publish(o, bluetooth_device::TRUSTED, v);
        blocked / Blocked => publish(o, bluetooth_device::BLOCKED, v);
        wake_allowed / WakeAllowed => publish(o, bluetooth_device::WAKE_ALLOWED, v);
        battery_available / BatteryAvailable => publish(o, bluetooth_device::BATTERY_AVAILABLE, v);
        battery / Battery => publish(o, bluetooth_device::BATTERY, v);
        adapter / Adapter => set_adapter(o, v);
    }}
    #[test]
    fn devices_follow_adapter() {
        use api::BluetoothEvent::*;
        let o = crate::tests::qml(
            r#"import Quickshell.Bluetooth
        Scope {
            property var bt: Bluetooth
            property var speaker: Bluetooth.defaultAdapter?.devices.values[0]
            property string name: speaker?.name ?? ""
        }"#,
        );
        let bt = o.get_named("bt").unwrap().as_object().unwrap();
        event(&bt, AdapterAdded("/hci0".into(), Default::default()));
        event(&bt, DefaultAdapterChanged(Some("/hci0".into())));
        event(
            &bt,
            DeviceAdded(
                "dev".into(),
                Box::new(api::Device { adapter: "/hci0".into(), name: "speaker".into(), ..Default::default() }),
            ),
        );
        assert_eq!(o.get_named("name").unwrap().text().as_ref(), "speaker");
        event(&bt, DeviceRemoved("dev".into()));
        assert!(o.get_named("name").unwrap().text().is_empty())
    }
}
