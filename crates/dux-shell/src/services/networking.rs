// Ported from src/network of dux-qt-runtime (LGPL-3.0-only).
use super::*;

pub(super) fn register(e: &Engine) {
    e.register(
        "Quickshell.Networking",
        &[],
        &[
            ("NetworkDevice", &NETWORK_DEVICE),
            ("NetworkConnectivity", &NETWORK_CONNECTIVITY),
            ("NetworkBackendType", &NETWORK_BACKEND_TYPE),
            ("ConnectionState", &CONNECTION_STATE),
            ("ConnectionFailReason", &CONNECTION_FAIL_REASON),
            ("DeviceType", &DEVICE_TYPE),
            ("WifiSecurityType", &WIFI_SECURITY_TYPE),
            ("WifiDeviceMode", &WIFI_DEVICE_MODE),
            ("Network", &NETWORK),
            ("Networking", &NETWORKING),
            ("WifiNetwork", &WIFI_NETWORK),
            ("WifiDevice", &WIFI_DEVICE),
            ("WiredDevice", &WIRED_DEVICE),
            ("NMDeviceState", &NMDEVICE_STATE),
            ("NMDeviceStateReason", &NMDEVICE_STATE_REASON),
            ("NMConnectionStateReason", &NMCONNECTION_STATE_REASON),
            ("NMSettings", &NMSETTINGS),
        ],
    );
}

class! {
    NETWORK_DEVICE "NetworkDevice", mod network_device {
        qt: "qs::network::NetworkDevice";
        kind: Kind::Abstract("Devices can only be acquired through Network");
        state: |_| Rc::new(Device::default());
        props {
            TYPE "type": Ty::Enum("Enum"), flag::READONLY;
            NAME "name": Ty::String, flag::READONLY;
            NETWORKS "networks": Ty::Object("ObjectModel"), flag::READONLY;
            ADDRESS "address": Ty::String, flag::READONLY;
            CONNECTED "connected": Ty::Bool, flag::READONLY;
            STATE "state": Ty::Enum("Enum"), flag::READONLY;
            NM_MANAGED "nmManaged": Ty::Bool;
            AUTOCONNECT "autoconnect": Ty::Bool;
        }
        signals {
            REQUEST_DISCONNECT "requestDisconnect";
            REQUEST_SET_AUTOCONNECT "requestSetAutoconnect"("autoconnect");
            REQUEST_SET_NM_MANAGED "requestSetNmManaged"("managed");
        }
        methods {
            "disconnect" => |o, a| command!(o, a, dux_services::network::Networks, |s| {
                o.emit(network_device::REQUEST_DISCONNECT, &[]);
                s.disconnect_device(&o.state::<Device>().unwrap().0.borrow());
            });
        }
    }
}

class! {
    NETWORK_CONNECTIVITY "NetworkConnectivity", mod network_connectivity {
        qt: "qs::network::NetworkConnectivity";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Unknown",
                1 => "Not connected to a network",
                2 => "Connection intercepted by a captive portal",
                3 => "Partial internet connectivity",
                4 => "Full internet connectivity",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Unknown = 0,
                None = 1,
                Portal = 2,
                Limited = 3,
                Full = 4,
            }
        }
    }
}

class! {
    NETWORK_BACKEND_TYPE "NetworkBackendType", mod network_backend_type {
        qt: "qs::network::NetworkBackendType";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "None",
                1 => "NetworkManager",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                None = 0,
                NetworkManager = 1,
            }
        }
    }
}

class! {
    CONNECTION_STATE "ConnectionState", mod connection_state {
        qt: "qs::network::ConnectionState";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Unknown",
                1 => "Connecting",
                2 => "Connected",
                3 => "Disconnecting",
                4 => "Disconnected",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Unknown = 0,
                Connecting = 1,
                Connected = 2,
                Disconnecting = 3,
                Disconnected = 4,
            }
        }
    }
}

class! {
    CONNECTION_FAIL_REASON "ConnectionFailReason", mod connection_fail_reason {
        qt: "qs::network::ConnectionFailReason";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Unknown",
                1 => "Secrets were required but not provided",
                2 => "Wi-Fi supplicant disconnected",
                3 => "Wi-Fi supplicant failed",
                4 => "Wi-Fi connection took too long to authenticate",
                5 => "Wi-Fi network could not be found",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Unknown = 0,
                NoSecrets = 1,
                WifiClientDisconnected = 2,
                WifiClientFailed = 3,
                WifiAuthTimeout = 4,
                WifiNetworkLost = 5,
            }
        }
    }
}

class! {
    DEVICE_TYPE "DeviceType", mod device_type {
        qt: "qs::network::DeviceType";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "None",
                1 => "Wifi",
                2 => "Wired",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                None = 0,
                Wifi = 1,
                Wired = 2,
            }
        }
    }
}

class! {
    WIFI_SECURITY_TYPE "WifiSecurityType", mod wifi_security_type {
        qt: "qs::network::WifiSecurityType";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "WPA3 Suite B 192-bit",
                1 => "WPA3",
                2 => "WPA2 Enterprise",
                3 => "WPA2",
                4 => "WPA Enterprise",
                5 => "WPA",
                6 => "WEP",
                7 => "Dynamic WEP",
                8 => "LEAP",
                9 => "OWE",
                10 => "Open",
                11 => "Unknown",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Wpa3SuiteB192 = 0,
                Sae = 1,
                Wpa2Eap = 2,
                Wpa2Psk = 3,
                WpaEap = 4,
                WpaPsk = 5,
                StaticWep = 6,
                DynamicWep = 7,
                Leap = 8,
                Owe = 9,
                Open = 10,
                Unknown = 11,
            }
        }
    }
}

class! {
    WIFI_DEVICE_MODE "WifiDeviceMode", mod wifi_device_mode {
        qt: "qs::network::WifiDeviceMode";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Ad-Hoc",
                1 => "Station",
                2 => "Access Point",
                3 => "Mesh",
                4 => "Unknown",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                AdHoc = 0,
                Station = 1,
                AccessPoint = 2,
                Mesh = 3,
                Unknown = 4,
            }
        }
    }
}

class! {
    NETWORK "Network", mod network {
        qt: "qs::network::Network";
        kind: Kind::Abstract("Network can only be acquired through networking devices");
        state: |_| Rc::new(Connection::default());
        props {
            NAME "name": Ty::String, flag::READONLY;
            DEVICE "device": Ty::Object("NetworkDevice"), flag::READONLY;
            NM_SETTINGS "nmSettings": Ty::Array, flag::READONLY;
            CONNECTED "connected": Ty::Bool, flag::READONLY;
            KNOWN "known": Ty::Bool, flag::READONLY;
            STATE "state": Ty::Enum("Enum"), flag::READONLY;
            STATE_CHANGING "stateChanging": Ty::Bool, flag::READONLY;
        }
        signals {
            CONNECTION_FAILED "connectionFailed"("reason");
            REQUEST_CONNECT "requestConnect";
            REQUEST_CONNECT_WITH_SETTINGS "requestConnectWithSettings"("settings");
            REQUEST_DISCONNECT "requestDisconnect";
            REQUEST_FORGET "requestForget";
        }
        methods {
            "connect" => |o, a| command!(o, a, dux_services::network::Networks, |s| {
                if let Some(id) = o.state::<Connection>().unwrap().id.borrow().clone() {
                    o.emit(network::REQUEST_CONNECT, a);
                    s.connect(&id);
                }
            });
            "connectWithSettings" => |o, a| command!(o, a, dux_services::network::Networks, |s| {
                if let Some(id) = o.state::<Connection>().unwrap().id.borrow().clone() {
                    o.emit(network::REQUEST_CONNECT_WITH_SETTINGS, a);
                    if let Some(p) = arg(a, 0).as_object()
                        && let Some(data) = p.state::<Settings>()
                    {
                        s.connect_with_settings(&id, &data.path.borrow());
                    }
                }
            });
            "disconnect" => |o, a| command!(o, a, dux_services::network::Networks, |s| {
                if let Some(id) = o.state::<Connection>().unwrap().id.borrow().clone() {
                    o.emit(network::REQUEST_DISCONNECT, a);
                    s.disconnect(&id);
                }
            });
            "forget" => |o, a| command!(o, a, dux_services::network::Networks, |s| {
                if let Some(id) = o.state::<Connection>().unwrap().id.borrow().clone() {
                    o.emit(network::REQUEST_FORGET, a);
                    s.forget(&id);
                }
            });
        }
    }
}

class! {
    NETWORKING "Networking", mod manager {
        qt: "qs::network::NetworkingQml";
        kind: Kind::Singleton;
        state: |_| Rc::new(Root);
        props {
            DEVICES "devices": Ty::Object("ObjectModel"), flag::READONLY;
            BACKEND "backend": Ty::Enum("Enum"), flag::READONLY;
            WIFI_ENABLED "wifiEnabled": Ty::Bool;
            WIFI_HARDWARE_ENABLED "wifiHardwareEnabled": Ty::Bool, flag::READONLY;
            CAN_CHECK_CONNECTIVITY "canCheckConnectivity": Ty::Bool, flag::READONLY;
            CONNECTIVITY_CHECK_ENABLED "connectivityCheckEnabled": Ty::Bool;
            CONNECTIVITY "connectivity": Ty::Enum("Enum"), flag::READONLY;
        }
        methods {
            "checkConnectivity" => |o, a| command!(o, a, dux_services::network::Networks, |s| {
                s.check_connectivity();
            });
        }
    }
}

class! {
    WIFI_NETWORK "WifiNetwork": NETWORK, mod wifi_network {
        qt: "qs::network::WifiNetwork";
        kind: Kind::Abstract("WifiNetwork can only be acquired through WifiDevice");
        props {
            SIGNAL_STRENGTH "signalStrength": Ty::Real, flag::READONLY;
            SECURITY "security": Ty::Enum("Enum"), flag::READONLY;
        }
        signals {
            REQUEST_CONNECT_WITH_PSK "requestConnectWithPsk"("psk");
        }
        methods {
            "connectWithPsk" => |o, a| command!(o, a, dux_services::network::Networks, |s| {
                if let Some(id) = o.state::<Connection>().unwrap().id.borrow().clone() {
                    o.emit(wifi_network::REQUEST_CONNECT_WITH_PSK, a);
                    s.connect_with_psk(&id, &arg(a, 0).to_string());
                }
            });
        }
    }
}

class! {
    WIFI_DEVICE "WifiDevice": NETWORK_DEVICE, mod wifi_device {
        qt: "qs::network::WifiDevice";
        kind: Kind::Abstract("provided by the service");
        props {
            SCANNER_ENABLED "scannerEnabled": Ty::Bool;
            MODE "mode": Ty::Enum("Enum"), flag::READONLY;
        }
    }
}

class! {
    WIRED_DEVICE "WiredDevice": NETWORK_DEVICE, mod wired_device {
        qt: "qs::network::WiredDevice";
        kind: Kind::Abstract("provided by the service");
        props {
            NETWORK "network": Ty::Object("Network"), flag::READONLY;
            LINK_SPEED "linkSpeed": Ty::Int, flag::READONLY;
            HAS_LINK "hasLink": Ty::Bool, flag::READONLY;
        }
    }
}

class! {
    NMDEVICE_STATE "NMDeviceState", mod nmdevice_state {
        qt: "qs::network::NMDeviceState";
        kind: Kind::Singleton;
        enums {
            "Enum" {
                Unknown = 0,
                Unmanaged = 10,
                Unavailable = 20,
                Disconnected = 30,
                Prepare = 40,
                Config = 50,
                NeedAuth = 60,
                IPConfig = 70,
                IPCheck = 80,
                Secondaries = 90,
                Activated = 100,
                Deactivating = 110,
                Failed = 120,
            }
        }
    }
}

class! {
    NMDEVICE_STATE_REASON "NMDeviceStateReason", mod nmdevice_state_reason {
        qt: "qs::network::NMDeviceStateReason";
        kind: Kind::Singleton;
        enums {
            "Enum" {
                None = 0,
                Unknown = 1,
                NowManaged = 2,
                NowUnmanaged = 3,
                ConfigFailed = 4,
                IpConfigUnavailable = 5,
                IpConfigExpired = 6,
                NoSecrets = 7,
                SupplicantDisconnect = 8,
                SupplicantConfigFailed = 9,
                SupplicantFailed = 10,
                SupplicantTimeout = 11,
                PppStartFailed = 12,
                PppDisconnect = 13,
                PppFailed = 14,
                DhcpStartFailed = 15,
                DhcpError = 16,
                DhcpFailed = 17,
                SharedStartFailed = 18,
                SharedFailed = 19,
                AutoIpStartFailed = 20,
                AutoIpError = 21,
                AutoIpFailed = 22,
                ModemBusy = 23,
                ModemNoDialTone = 24,
                ModemNoCarrier = 25,
                ModemDialTimeout = 26,
                ModemDialFailed = 27,
                ModemInitFailed = 28,
                GsmApnFailed = 29,
                GsmRegistrationNotSearching = 30,
                GsmRegistrationDenied = 31,
                GsmRegistrationTimeout = 32,
                GsmRegistrationFailed = 33,
                GsmPinCheckFailed = 34,
                FirmwareMissing = 35,
                Removed = 36,
                Sleeping = 37,
                ConnectionRemoved = 38,
                UserRequested = 39,
                Carrier = 40,
                ConnectionAssumed = 41,
                SupplicantAvailable = 42,
                ModemNotFound = 43,
                BtFailed = 44,
                GsmSimNotInserted = 45,
                GsmSimPinRequired = 46,
                GsmSimPukRequired = 47,
                GsmSimWrong = 48,
                InfinibandMode = 49,
                DependencyFailed = 50,
                Br2684Failed = 51,
                ModemManagerUnavailable = 52,
                SsidNotFound = 53,
                SecondaryConnectionFailed = 54,
                DcbFcoeFailed = 55,
                TeamdControlFailed = 56,
                ModemFailed = 57,
                ModemAvailable = 58,
                SimPinIncorrect = 59,
                NewActivation = 60,
                ParentChanged = 61,
                ParentManagedChanged = 62,
                OvsdbFailed = 63,
                IpAddressDuplicate = 64,
                IpMethodUnsupported = 65,
                SriovConfigurationFailed = 66,
                PeerNotFound = 67,
                DeviceHandlerFailed = 68,
                UnmanagedByDefault = 69,
                UnmanagedExternalDown = 70,
                UnmanagedLinkNotInit = 71,
                UnmanagedQuitting = 72,
                UnmanagedManagerDisabled = 73,
                UnmanagedUserConf = 74,
                UnmanagedUserExplicit = 75,
                UnmanagedUserSettings = 76,
                UnmanagedUserUdev = 77,
                NetworkingOff = 78,
            }
        }
    }
}

class! {
    NMCONNECTION_STATE_REASON "NMConnectionStateReason", mod nmconnection_state_reason {
        qt: "qs::network::NMConnectionStateReason";
        kind: Kind::Singleton;
        enums {
            "Enum" {
                Unknown = 0,
                None = 1,
                UserDisconnected = 2,
                DeviceDisconnected = 3,
                ServiceStopped = 4,
                IpConfigInvalid = 5,
                ConnectTimeout = 6,
                ServiceStartTimeout = 7,
                ServiceStartFailed = 8,
                NoSecrets = 9,
                LoginFailed = 10,
                ConnectionRemoved = 11,
                DependencyFailed = 12,
                DeviceRealizeFailed = 13,
                DeviceRemoved = 14,
            }
        }
    }
}

class! {
    NMSETTINGS "NMSettings", mod nmsettings {
        qt: "qs::network::NMSettings";
        kind: Kind::Abstract("provided by the service");
        state: |_| Rc::new(Settings::default());
        props {
            ID "id": Ty::String, flag::READONLY;
            UUID "uuid": Ty::String, flag::READONLY;
        }
        signals {
            LOADED "loaded";
            SETTINGS_CHANGED "settingsChanged"("settings");
        }
        methods {
            "clearSecrets" => |o, a| command!(o, a, dux_services::network::Networks, |s| {
                s.clear_secrets(&o.state::<Settings>().unwrap().path.borrow());
            });
            "forget" => |o, a| command!(o, a, dux_services::network::Networks, |s| {
                s.forget_settings(&o.state::<Settings>().unwrap().path.borrow());
            });
            "write" => |o, a| command!(o, a, dux_services::network::Networks, |s| {
                s.write_settings(&o.state::<Settings>().unwrap().path.borrow(), linux::changes(o, &arg(a, 0)));
            });
            "read" => nmsettings_read;
        }
    }
}
struct Root;
impl Native for Root {
    fn begin(&self, o: &Obj) {
        model(o, manager::DEVICES);
        #[cfg(target_os = "linux")]
        {
            use dux_services::network::Networks;
            let (env, log) = environment(o);
            listen!(o, Networks, Rc::new(Networks::start(&env, &log, o.engine().waker())), linux::event);
        }
    }
    #[cfg(target_os = "linux")]
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        use manager::*;
        if slot == DEVICES {
            return Some(v);
        }
        let s = o.engine().provided::<dux_services::network::Networks>()?;
        match slot {
            WIFI_ENABLED => s.set_wifi_enabled(v.truthy()),
            CONNECTIVITY_CHECK_ENABLED => s.set_connectivity_check_enabled(v.truthy()),
            _ => return Some(v),
        }
        None
    }
}
#[derive(Default)]
struct Device(#[cfg(target_os = "linux")] RefCell<String>);
impl Native for Device {
    fn begin(&self, o: &Obj) {
        model(o, network_device::NETWORKS)
    }
    #[cfg(target_os = "linux")]
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        use network_device::*;
        if slot == NETWORKS {
            return Some(v);
        }
        let s = o.engine().provided::<dux_services::network::Networks>()?;
        let path = self.0.borrow().clone();
        match slot {
            NM_MANAGED => {
                o.emit(REQUEST_SET_NM_MANAGED, std::slice::from_ref(&v));
                s.set_nm_managed(&path, v.truthy())
            }
            AUTOCONNECT => {
                o.emit(REQUEST_SET_AUTOCONNECT, std::slice::from_ref(&v));
                s.set_autoconnect(&path, v.truthy())
            }
            wifi_device::SCANNER_ENABLED if o.is_class(&WIFI_DEVICE) => s.set_scanner_enabled(&path, v.truthy()),
            _ => return Some(v),
        }
        None
    }
}
#[derive(Default)]
struct Settings {
    #[cfg(target_os = "linux")]
    path: RefCell<String>,
    data: RefCell<Value>,
}
impl Native for Settings {}
#[derive(Default)]
struct Connection {
    #[cfg(target_os = "linux")]
    id: RefCell<Option<dux_services::network::NetworkId>>,
}
impl Native for Connection {}
fn nmsettings_read(o: &Obj, _: &[Value]) -> ResultValue {
    Ok(o.engine().js().as_map(&o.state::<Settings>().unwrap().data.borrow()))
}
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use dux_services::{network as api, variant::Variant};
    #[derive(Default)]
    struct Index {
        devices: Objects<String>,
        networks: Objects<api::NetworkId>,
        profiles: Objects<String>,
    }
    fn set_data(o: &Obj, data: dux_services::variant::VariantMap) {
        let settings = crate::variant::variant_map(o, &data);
        o.state::<Settings>().unwrap().data.replace(settings.clone());
        o.emit(nmsettings::SETTINGS_CHANGED, &[settings]);
    }
    fn settings(o: &Obj, paths: Vec<String>) {
        let index = o.engine().provided_or(Index::default);
        let list = paths.iter().filter_map(|p| index.profiles.get(p)).map(Value::from).collect::<Vec<_>>();
        publish(o, network::NM_SETTINGS, list);
    }
    pub(super) fn event(o: &Obj, event: api::NetworkEvent) {
        use api::NetworkEvent::*;
        use manager::*;
        let index = o.engine().provided_or(Index::default);
        match event {
            Changed(change) => {
                use api::NetworkingChange::*;
                match change {
                    Backend(v) => publish(o, BACKEND, v as i32),
                    WifiEnabled(v) => publish(o, WIFI_ENABLED, v),
                    WifiHardwareEnabled(v) => publish(o, WIFI_HARDWARE_ENABLED, v),
                    CanCheckConnectivity(v) => publish(o, CAN_CHECK_CONNECTIVITY, v),
                    ConnectivityCheckEnabled(v) => publish(o, CONNECTIVITY_CHECK_ENABLED, v),
                    Connectivity(v) => publish(o, CONNECTIVITY, v as i32),
                }
            }
            DeviceAdded(path, data) => {
                let class = match data.kind {
                    api::DeviceType::Wifi => &WIFI_DEVICE,
                    api::DeviceType::Wired => &WIRED_DEVICE,
                    _ => &NETWORK_DEVICE,
                };
                let d = child(o, class);
                d.state::<Device>().unwrap().0.replace(path.clone());
                index.devices.insert(path, &d);
                fill_network_device(&d, *data);
                append(o, DEVICES, &d);
            }
            DeviceChanged(path, c) => {
                if let Some(d) = index.devices.get(&path) {
                    change_network_device(&d, c)
                }
            }
            DeviceRemoved(path) => {
                if let Some(d) = index.devices.take(&path) {
                    remove(o, DEVICES, &d);
                    d.destroy()
                }
            }
            SettingsAdded(path, data) => {
                let p = child(o, &NMSETTINGS);
                p.state::<Settings>().unwrap().path.replace(path.clone());
                index.profiles.insert(path, &p);
                fill_nmsettings(&p, data);
                p.emit(nmsettings::LOADED, &[]);
            }
            SettingsChanged(path, c) => {
                if let Some(p) = index.profiles.get(&path) {
                    change_nmsettings(&p, c)
                }
            }
            SettingsRemoved(path) => {
                if let Some(p) = index.profiles.take(&path) {
                    p.destroy_later()
                }
            }
            NetworkAdded(id, data) => {
                if let Some(d) = index.devices.get(&id.device) {
                    let n = child(&d, if d.is_class(&WIFI_DEVICE) { &WIFI_NETWORK } else { &NETWORK });
                    n.state::<Connection>().unwrap().id.replace(Some(id.clone()));
                    index.networks.insert(id, &n);
                    n.set(network::DEVICE, d.clone());
                    fill_network(&n, *data);
                    append(&d, network_device::NETWORKS, &n);
                    if d.is_class(&WIRED_DEVICE) {
                        d.set(wired_device::NETWORK, n)
                    }
                }
            }
            NetworkChanged(id, c) => {
                if let Some(n) = index.networks.get(&id) {
                    change_network(&n, c)
                }
            }
            NetworkRemoved(id) => {
                if let Some(n) = index.networks.take(&id) {
                    if let Some(d) = n.parent() {
                        remove(&d, network_device::NETWORKS, &n);
                        if d.is_class(&WIRED_DEVICE) {
                            d.set(wired_device::NETWORK, Value::Null)
                        }
                    }
                    n.destroy_later()
                }
            }
            ConnectionFailed(id, reason) => {
                if let Some(n) = index.networks.get(&id) {
                    n.emit(network::CONNECTION_FAILED, &[(reason as i32).into()])
                }
            }
        }
    }
    fn entries(o: &Obj, v: &Value) -> Vec<(Rc<str>, Value)> {
        if let Value::Js(r) = v { o.engine().js().entries(r) } else { Vec::new() }
    }
    fn variant(o: &Obj, v: Value, depth: usize) -> Option<Variant> {
        if depth > 32 {
            return None;
        }
        Some(match v {
            Value::Bool(v) => Variant::Bool(v),
            Value::Number(v) => Variant::Double(v),
            Value::String(s) => Variant::String(s.to_string()),
            Value::Js(ref r) if o.engine().js().is_array(r) => {
                Variant::List(values(o, &v).into_iter().filter_map(|v| variant(o, v, depth + 1)).collect())
            }
            Value::Js(_) => Variant::Map(
                entries(o, &v)
                    .into_iter()
                    .filter_map(|(k, v)| Some((k.to_string(), variant(o, v, depth + 1)?)))
                    .collect(),
            ),
            _ => return None,
        })
    }
    pub(super) fn changes(o: &Obj, v: &Value) -> api::SettingsChanges {
        entries(o, v)
            .into_iter()
            .map(|(name, group)| {
                (
                    name.to_string(),
                    entries(o, &group).into_iter().map(|(k, v)| (k.to_string(), variant(o, v, 0))).collect(),
                )
            })
            .collect()
    }
    projection! { fill_network_device, change_network_device, Device, DeviceChange, |o, v| {
        kind / Kind => publish(o, network_device::TYPE, v as i32);
        name / Name => publish(o, network_device::NAME, v);
        address / Address => publish(o, network_device::ADDRESS, v);
        connected / Connected => publish(o, network_device::CONNECTED, v);
        state / State => publish(o, network_device::STATE, v as i32);
        nm_managed / NmManaged => publish(o, network_device::NM_MANAGED, v);
        autoconnect / Autoconnect => publish(o, network_device::AUTOCONNECT, v);
        mode / Mode => {
            if o.is_class(&WIFI_DEVICE) {
                publish(o, wifi_device::MODE, v as i32)
            }
        };
        scanner_enabled / ScannerEnabled => {
            if o.is_class(&WIFI_DEVICE) {
                publish(o, wifi_device::SCANNER_ENABLED, v)
            }
        };
        link_speed / LinkSpeed => {
            if o.is_class(&WIRED_DEVICE) {
                publish(o, wired_device::LINK_SPEED, v)
            }
        };
        has_link / HasLink => {
            if o.is_class(&WIRED_DEVICE) {
                publish(o, wired_device::HAS_LINK, v)
            }
        };
    }}
    projection! { fill_network, change_network, Network, NetworkChange, |o, v| {
        name / Name => publish(o, network::NAME, v);
        connected / Connected => publish(o, network::CONNECTED, v);
        known / Known => publish(o, network::KNOWN, v);
        state / State => publish(o, network::STATE, v as i32);
        state_changing / StateChanging => publish(o, network::STATE_CHANGING, v);
        nm_settings / NmSettings => settings(o, v);
        signal_strength / SignalStrength => {
            if o.is_class(&WIFI_NETWORK) {
                publish(o, wifi_network::SIGNAL_STRENGTH, v)
            }
        };
        security / Security => {
            if o.is_class(&WIFI_NETWORK) {
                publish(o, wifi_network::SECURITY, v as i32)
            }
        };
    }}
    projection! { fill_nmsettings, change_nmsettings, NmSettings, NmSettingsChange, |o, v| {
        id / Id => publish(o, nmsettings::ID, v);
        uuid / Uuid => publish(o, nmsettings::UUID, v);
        settings / Settings => set_data(o, v);
    }}
    #[test]
    fn wired_network() {
        use api::{NetworkEvent::*, NetworkId};
        let o = crate::tests::qml(
            r#"import Quickshell.Networking
        Scope {
            property var dev: Networking.devices.values[0]
            property string name: dev?.network?.nmSettings[0]?.id ?? ""
        }"#,
        );
        let e = o.engine();
        let root = e.singleton(&e.native_type(&NETWORKING)).unwrap();
        event(&root, SettingsAdded("s".into(), api::NmSettings { id: "Local".into(), ..Default::default() }));
        event(
            &root,
            DeviceAdded("d".into(), Box::new(api::Device { kind: api::DeviceType::Wired, ..Default::default() })),
        );
        let id = NetworkId { device: "d".into(), ssid: String::new() };
        event(
            &root,
            NetworkAdded(id.clone(), Box::new(api::Network { nm_settings: vec!["s".into()], ..Default::default() })),
        );
        assert_eq!(o.get_named("name").unwrap().text().as_ref(), "Local");
        event(&root, NetworkRemoved(id));
        assert!(o.get_named("name").unwrap().text().is_empty());
    }
}
