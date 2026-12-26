//! Network devices, the networks they reach, and connecting to them, from NetworkManager.
//!
//! Ported from src/network/{device,network,wifi,wired,qml,enums}.cpp and
//! src/network/nm/{backend,device,wireless,wired,network,accesspoint,active_connection}.cpp of dux-qt-runtime
//! (LGPL-3.0-only).

mod security;
mod settings;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use security::{Abilities, security_of_settings};
use settings::{SettingsMap, changed, readable, setting};

use crate::dbus::{
    Bus, BusKind, ObjectPath, Prop, Props, PropsEvent, Remote, SignalRule, State, SubscriptionId, Target, TimerId,
    Value, error_message, required, spawn,
};
use crate::env::Env;
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::qt::text::quote;
use crate::service::{EventSender, Waker, channel, named_enum, observed};
use crate::variant::VariantMap;
pub use security::WifiSecurity;
pub use settings::SettingsChanges;

const NETWORK: Category = Category::new("quickshell.network", Level::Warning);
const DEVICE: Category = Category::new("quickshell.network.device", Level::Warning);
const MANAGER: Category = Category::new("quickshell.network.networkmanager", Level::Warning);
const SETTINGS: Category = Category::new("quickshell.network.nm_settings", Level::Warning);
const WIFI: Category = Category::new("quickshell.wifinetwork", Level::Warning);

const SERVICE: &str = "org.freedesktop.NetworkManager";
const PATH: &str = "/org/freedesktop/NetworkManager";
const DEVICE_INTERFACE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS_INTERFACE: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const WIRED_INTERFACE: &str = "org.freedesktop.NetworkManager.Device.Wired";
const ACCESS_POINT_INTERFACE: &str = "org.freedesktop.NetworkManager.AccessPoint";
const ACTIVE_INTERFACE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const SETTINGS_INTERFACE: &str = "org.freedesktop.NetworkManager.Settings.Connection";

/// NetworkManager refuses to scan more often than every ten seconds.
const SCAN_INTERVAL: Duration = Duration::from_millis(10_001);

named_enum! {
    pub enum Backend: u8 {
        None = 0 => "None",
        NetworkManager = 1 => "NetworkManager",
    }
}

named_enum! {
    /// How far the internet can be reached.
    pub enum Connectivity: u8 {
        Unknown = 0 => "Unknown",
        None = 1 => "Not connected to a network",
        Portal = 2 => "Connection intercepted by a captive portal",
        Limited = 3 => "Partial internet connectivity",
        Full = 4 => "Full internet connectivity",
    }
}

named_enum! {
    pub enum ConnectionState: u8 {
        Unknown = 0 => "Unknown",
        Connecting = 1 => "Connecting",
        Connected = 2 => "Connected",
        Disconnecting = 3 => "Disconnecting",
        Disconnected = 4 => "Disconnected",
    }
}

named_enum! {
    pub enum FailReason: u8 {
        Unknown = 0 => "Unknown",
        NoSecrets = 1 => "Secrets were required but not provided",
        WifiClientDisconnected = 2 => "Wi-Fi supplicant disconnected",
        WifiClientFailed = 3 => "Wi-Fi supplicant failed",
        WifiAuthTimeout = 4 => "Wi-Fi connection took too long to authenticate",
        WifiNetworkLost = 5 => "Wi-Fi network could not be found",
    }
}

named_enum! {
    pub enum DeviceType: u8 {
        None = 0 => "None",
        Wifi = 1 => "Wifi",
        Wired = 2 => "Wired",
    }
}

named_enum! {
    pub enum WifiMode: u8 {
        AdHoc = 0 => "Ad-Hoc",
        Station = 1 => "Station",
        AccessPoint = 2 => "Access Point",
        Mesh = 3 => "Mesh",
        Unknown = 4 => "Unknown",
    }
}

observed! {
    pub struct Networking / NetworkingChange {
        backend / Backend: Backend = Backend::None,
        wifi_enabled / WifiEnabled: bool = false,
        /// Off by a switch of the machine.
        wifi_hardware_enabled / WifiHardwareEnabled: bool = false,
        can_check_connectivity / CanCheckConnectivity: bool = false,
        connectivity_check_enabled / ConnectivityCheckEnabled: bool = false,
        connectivity / Connectivity: Connectivity = Connectivity::Unknown,
    }
}

observed! {
    pub struct Device / DeviceChange {
        /// Never changes.
        kind / Kind: DeviceType = DeviceType::None,
        /// Of the interface, like "eth0".
        name / Name: String = String::new(),
        address / Address: String = String::new(),
        connected / Connected: bool = false,
        state / State: ConnectionState = ConnectionState::Unknown,
        nm_managed / NmManaged: bool = false,
        autoconnect / Autoconnect: bool = false,
        /// Of Wi-Fi devices.
        mode / Mode: WifiMode = WifiMode::Unknown,
        /// Of Wi-Fi devices.
        scanner_enabled / ScannerEnabled: bool = false,
        /// Of wired devices, in megabits per second.
        link_speed / LinkSpeed: u32 = 0,
        /// Of wired devices: whether a cable is plugged in.
        has_link / HasLink: bool = false,
    }
}

observed! {
    pub struct Network / NetworkChange {
        name / Name: String = String::new(),
        connected / Connected: bool = false,
        known / Known: bool = false,
        state / State: ConnectionState = ConnectionState::Disconnected,
        state_changing / StateChanging: bool = false,
        /// The paths of its settings profiles.
        nm_settings / NmSettings: Vec<String> = Vec::new(),
        /// Of Wi-Fi networks, from 0 to 1.
        signal_strength / SignalStrength: f64 = 0.0,
        /// Of Wi-Fi networks.
        security / Security: WifiSecurity = WifiSecurity::Unknown,
    }
}

observed! {
    /// A settings profile.
    pub struct NmSettings / NmSettingsChange {
        id / Id: String = String::new(),
        uuid / Uuid: String = String::new(),
        /// Without the secrets.
        settings / Settings: VariantMap = VariantMap::new(),
    }
}

/// Which network of which device. Devices have as many as they see, but wired ones just one.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NetworkId {
    pub device: String,
    /// The name of a Wi-Fi network, empty for a wired one.
    pub ssid: String,
}

/// Devices and settings are named by their object path.
#[derive(Clone, Debug, PartialEq)]
pub enum NetworkEvent {
    Changed(NetworkingChange),
    DeviceAdded(String, Box<Device>),
    DeviceChanged(String, DeviceChange),
    /// Its networks were removed before.
    DeviceRemoved(String),
    /// It is in reach, or was connected to before.
    NetworkAdded(NetworkId, Box<Network>),
    NetworkChanged(NetworkId, NetworkChange),
    NetworkRemoved(NetworkId),
    /// May come for a network that was just removed.
    ConnectionFailed(NetworkId, FailReason),
    /// Comes before the first network that has it.
    SettingsAdded(String, NmSettings),
    SettingsChanged(String, NmSettingsChange),
    SettingsRemoved(String),
}

pub struct Networks {
    remote: Remote<Service>,
    events: Receiver<NetworkEvent>,
}

impl Networks {
    pub fn start(env: &Env, logger: &Logger, waker: Waker) -> Self {
        let (sender, events) = channel(waker);
        let remote = spawn(
            "networkmanager",
            BusKind::System,
            env,
            logger,
            |bus| Service::new(bus, sender),
            |logger| {
                log!(logger, MANAGER, Warning, "Could not connect to DBus. NetworkManager backend will not work.");
            },
        );
        Self { remote, events }
    }

    pub fn drain(&self) -> impl Iterator<Item = NetworkEvent> {
        self.events.try_iter()
    }

    pub fn set_wifi_enabled(&self, enabled: bool) {
        self.remote.run(move |state, bus| state.manager.set(bus, "WirelessEnabled", enabled.into()));
    }

    pub fn set_connectivity_check_enabled(&self, enabled: bool) {
        self.remote.run(move |state, bus| state.manager.set(bus, "ConnectivityCheckEnabled", enabled.into()));
    }

    /// Checks again now, for after a portal was dealt with.
    pub fn check_connectivity(&self) {
        self.remote.run(|state, bus| {
            if state.known.connectivity_check_enabled && state.known.can_check_connectivity {
                bus.call(&state.manager.target.clone(), "CheckConnectivity", &(), |_, bus, reply| {
                    if let Err(error) = reply {
                        log!(bus.logger, MANAGER, Info, "Failed to check connectivity: {}", error_message(&error));
                    }
                });
            }
        });
    }

    fn device(&self, path: &str, command: impl FnOnce(&mut DeviceEntry, &mut Bus<Service>) + Send + 'static) {
        let path = path.to_owned();
        self.remote.run(move |state, bus| {
            if let Some(Some(device)) = state.devices.get_mut(&path) {
                command(device, bus);
            }
        });
    }

    /// Disconnects a device and keeps it from connecting on its own again.
    pub fn disconnect_device(&self, device: &str) {
        self.device(device, |device, bus| {
            let state = device.known.state;
            if matches!(state, ConnectionState::Disconnected | ConnectionState::Disconnecting) {
                let (name, state) = (&device.known.name, state.name().to_lowercase());
                log!(bus.logger, DEVICE, Critical, "Device {name} is already {state}");
            } else {
                device.disconnect(bus);
            }
        });
    }

    pub fn set_autoconnect(&self, device: &str, autoconnect: bool) {
        self.device(device, move |device, bus| device.props.set(bus, "Autoconnect", autoconnect.into()));
    }

    pub fn set_nm_managed(&self, device: &str, managed: bool) {
        self.device(device, move |device, bus| device.props.set(bus, "Managed", managed.into()));
    }

    /// While it is on, a Wi-Fi device looks for networks and those it was never connected to are shown.
    pub fn set_scanner_enabled(&self, device: &str, enabled: bool) {
        let path = device.to_owned();
        self.device(device, move |device, bus| {
            let Kind::Wifi(wifi) = &mut device.kind else { return };
            if wifi.scanning != enabled {
                wifi.scanning = enabled;
                if let Some(timer) = wifi.scan_timer.take() {
                    bus.cancel(timer);
                }
                if enabled {
                    device.scan(bus, &path);
                }
            }
        });
    }

    fn network(
        &self,
        network: &NetworkId,
        command: impl FnOnce(&mut Service, &mut Bus<Service>, &NetworkId, NetworkInfo) + Send + 'static,
    ) {
        let id = network.clone();
        self.remote.run(move |state, bus| {
            let Some(Some(device)) = state.devices.get(&id.device) else { return };
            if let Some(network) = device.networks(&state.settings).remove(&id.ssid) {
                command(state, bus, &id, network);
            }
        });
    }

    fn disconnected_network(
        &self,
        network: &NetworkId,
        command: impl FnOnce(&mut Service, &mut Bus<Service>, &NetworkId, NetworkInfo) + Send + 'static,
    ) {
        self.network(network, |state, bus, id, network| {
            if network.shown.connected {
                log!(bus.logger, NETWORK, Critical, "{} is already connected.", network.shown.name);
            } else {
                command(state, bus, id, network);
            }
        });
    }

    /// Fails with `NoSecrets` if a password is needed that isn't known.
    pub fn connect(&self, network: &NetworkId) {
        self.disconnected_network(network, |state, bus, id, network| match network.settings {
            Some(settings) => state.activate(bus, &settings, &id.device),
            None => state.add_and_activate(bus, SettingsMap::new(), &id.device, network.access_point.as_deref()),
        });
    }

    /// Connects with one of the network's settings profiles.
    pub fn connect_with_settings(&self, network: &NetworkId, settings: &str) {
        let settings = settings.to_owned();
        self.disconnected_network(network, move |state, bus, id, network| {
            if network.shown.nm_settings.contains(&settings) {
                state.activate(bus, &settings, &id.device);
            }
        });
    }

    /// Connects with a password, which NetworkManager remembers. Fails with `NoSecrets` if it is wrong.
    pub fn connect_with_psk(&self, network: &NetworkId, psk: &str) {
        const SECURITY: &str = "802-11-wireless-security";
        let secrets = HashMap::from([("psk".to_owned(), Value::from(psk))]);
        self.disconnected_network(network, |state, bus, id, network| {
            if !matches!(network.shown.security, WifiSecurity::WpaPsk | WifiSecurity::Wpa2Psk | WifiSecurity::Sae) {
                let name = &network.shown.name;
                log!(bus.logger, WIFI, Critical, "{name} has the wrong security type for a PSK.");
            } else if let Some(path) = network.settings {
                let Some(entry) = state.settings.get(&path) else { return };
                let mut settings = entry.map.clone();
                settings.entry(SECURITY.to_owned()).or_default().extend(secrets);
                let device = id.device.clone();
                bus.call(&entry.target.clone(), "Update", &(settings,), move |state, bus, reply| match reply {
                    Err(error) => {
                        log!(bus.logger, MANAGER, Info, "Failed to write PSK: {}", error_message(&error));
                    }
                    Ok(_) if state.settings.contains_key(&path) => state.activate(bus, &path, &device),
                    Ok(_) => {
                        log!(bus.logger, MANAGER, Info, "Failed to connectWithPsk: The settings disappeared.");
                    }
                });
            } else if network.access_point.is_some() {
                let secrets = SettingsMap::from([(SECURITY.to_owned(), secrets)]);
                state.add_and_activate(bus, secrets, &id.device, network.access_point.as_deref());
            }
        });
    }

    pub fn disconnect(&self, network: &NetworkId) {
        self.network(network, |state, bus, id, network| {
            if !network.shown.connected {
                log!(bus.logger, NETWORK, Critical, "{} is not currently connected", network.shown.name);
            } else if let Some(Some(device)) = state.devices.get(&id.device) {
                device.disconnect(bus);
            }
        });
    }

    /// Deletes all settings profiles of a network.
    pub fn forget(&self, network: &NetworkId) {
        self.network(network, |state, bus, _, network| {
            for path in &network.shown.nm_settings {
                state.forget_settings(bus, path);
            }
        });
    }

    /// Deletes a settings profile.
    pub fn forget_settings(&self, settings: &str) {
        let path = settings.to_owned();
        self.remote.run(move |state, bus| state.forget_settings(bus, &path));
    }

    pub fn clear_secrets(&self, settings: &str) {
        let path = settings.to_owned();
        self.remote.run(move |state, bus| {
            let Some(settings) = state.settings.get(&path) else { return };
            bus.call(&settings.target.clone(), "ClearSecrets", &(), move |_, bus, reply| match reply {
                Err(error) => {
                    log!(
                        bus.logger,
                        NETWORK,
                        Warning,
                        "Failed to clear secrets for {}: {}",
                        quote(&path),
                        error_message(&error)
                    );
                }
                Ok(_) => log!(bus.logger, NETWORK, Debug, "Cleared secrets for {}", quote(&path)),
            });
        });
    }

    /// Changes some of the settings in a profile and saves it.
    pub fn write_settings(&self, settings: &str, changes: SettingsChanges) {
        let path = settings.to_owned();
        self.remote.run(move |state, bus| {
            let Some(settings) = state.settings.get(&path) else { return };
            let (map, wrong) = changed(&settings.map, &changes);
            if !wrong.is_empty() {
                let wrong = wrong.join(", ");
                log!(
                    bus.logger,
                    SETTINGS,
                    Warning,
                    "A write to {path} has received bad types for the following settings: {wrong}"
                );
            }
            bus.call(&settings.target.clone(), "Update", &(map,), move |_, bus, reply| match reply {
                Err(error) => {
                    log!(
                        bus.logger,
                        NETWORK,
                        Warning,
                        "Failed to update settings for {}: {}",
                        quote(&path),
                        error_message(&error)
                    );
                }
                Ok(_) => log!(bus.logger, SETTINGS, Debug, "Successful write to {path}"),
            });
        });
    }
}

const MANAGER_PROPERTIES: &[Prop] = &[
    required("WirelessEnabled", "b"),
    required("WirelessHardwareEnabled", "b"),
    required("Connectivity", "u"),
    required("ConnectivityCheckAvailable", "b"),
    required("ConnectivityCheckEnabled", "b"),
];

const DEVICE_PROPERTIES: &[Prop] = &[
    required("Interface", "s"),
    required("HwAddress", "s"),
    required("Managed", "b"),
    required("State", "u"),
    required("Autoconnect", "b"),
    required("AvailableConnections", "ao"),
    required("ActiveConnection", "o"),
    required("InterfaceFlags", "u"),
];

const WIRELESS_PROPERTIES: &[Prop] = &[
    required("LastScan", "x"),
    required("WirelessCapabilities", "u"),
    required("ActiveAccessPoint", "o"),
    required("Mode", "u"),
];

const WIRED_PROPERTIES: &[Prop] = &[required("Speed", "u")];

const ACCESS_POINT_PROPERTIES: &[Prop] = &[
    required("Ssid", "ay"),
    required("Strength", "y"),
    required("Flags", "u"),
    required("WpaFlags", "u"),
    required("RsnFlags", "u"),
    required("Mode", "u"),
];

const ACTIVE_PROPERTIES: &[Prop] = &[required("Connection", "o"), required("State", "u")];

/// NMDeviceInterfaceFlags
const CARRIER: u32 = 0x10000;
// NM80211Mode
const MODE_AD_HOC: u32 = 1;
const MODE_INFRASTRUCTURE: u32 = 2;
/// NMDeviceState
const DEVICE_FAILED: u32 = 120;
/// NMActiveConnectionStateReason
const REASON_DEVICE_DISCONNECTED: u32 = 3;

struct ActiveConnection {
    path: String,
    props: Props<Service>,
    state_changes: SubscriptionId,
    reason: u32,
}

struct Wifi {
    props: Props<Service>,
    access_points: BTreeMap<String, Props<Service>>,
    subscriptions: [SubscriptionId; 2],
    scanning: bool,
    scan_timer: Option<TimerId>,
    last_request: Option<Instant>,
}

enum Kind {
    Wifi(Wifi),
    Wired(Props<Service>),
}

struct DeviceEntry {
    kind: Kind,
    props: Props<Service>,
    state_changes: SubscriptionId,
    active: Option<ActiveConnection>,
    last_fail: u32,
    /// NetworkManager's reason for the state of a connection, by network.
    reasons: BTreeMap<String, u32>,
    known: Device,
    announced: bool,
    shown: BTreeMap<String, Network>,
}

/// A network with what it takes to connect to it.
struct NetworkInfo {
    shown: Network,
    visible: bool,
    /// The settings profile to use.
    settings: Option<String>,
    /// The access point to use, if there is one.
    access_point: Option<String>,
    reason: Option<u32>,
}

struct SettingsEntry {
    target: Target,
    updates: SubscriptionId,
    map: SettingsMap,
    loaded: bool,
    /// Read since the owner was told last.
    fresh: bool,
    known: Option<NmSettings>,
}

impl SettingsEntry {
    fn text(&self, group: &str, key: &str) -> String {
        let value = setting(&self.map, group, key);
        value.and_then(Value::as_str).unwrap_or_default().to_owned()
    }

    /// The network that a profile is for, if it is to join one.
    fn ssid(&self) -> Option<String> {
        const GROUP: &str = "802-11-wireless";
        if self.text("connection", "id").is_empty() || self.text("connection", "uuid").is_empty() {
            return None;
        }
        // Without a mode it is this one.
        let joins = matches!(&*self.text(GROUP, "mode"), "" | "infrastructure");
        let ssid = String::from_utf8_lossy(setting(&self.map, GROUP, "ssid")?.as_bytes()?).into_owned();
        (joins && !ssid.is_empty()).then_some(ssid)
    }

    fn read(&self) -> NmSettings {
        NmSettings {
            id: self.text("connection", "id"),
            uuid: self.text("connection", "uuid"),
            settings: readable(&self.map),
        }
    }
}

type AllSettings = BTreeMap<String, SettingsEntry>;

fn target(path: &str, interface: &'static str) -> Target {
    Target::new(SERVICE, path, interface)
}

fn object(path: &str) -> ObjectPath {
    ObjectPath::new(path).unwrap_or_else(|_| ObjectPath::from_static("/"))
}

fn device_state(state: u32) -> ConnectionState {
    match state {
        30 => ConnectionState::Disconnected,
        40..=90 => ConnectionState::Connecting,
        100 => ConnectionState::Connected,
        110..=DEVICE_FAILED => ConnectionState::Disconnecting,
        _ => ConnectionState::Unknown,
    }
}

impl DeviceEntry {
    fn disconnect(&self, bus: &mut Bus<Service>) {
        let name = self.known.name.clone();
        bus.call(&self.props.target.clone(), "Disconnect", &(), move |_, bus, reply| {
            if let Err(error) = reply {
                log!(bus.logger, MANAGER, Warning, "Failed to disconnect {name}: {}", error_message(&error));
            }
        });
    }

    fn is_ready(&self) -> bool {
        self.props.is_ready()
            && match &self.kind {
                Kind::Wifi(wifi) => wifi.props.is_ready(),
                Kind::Wired(props) => props.is_ready(),
            }
    }

    fn read(&self) -> Device {
        let props = &self.props;
        let state = device_state(props.u32("State"));
        let device = Device {
            name: props.str("Interface"),
            address: props.str("HwAddress"),
            connected: state == ConnectionState::Connected,
            state,
            nm_managed: props.bool("Managed"),
            autoconnect: props.bool("Autoconnect"),
            ..Device::default()
        };
        match &self.kind {
            Kind::Wifi(wifi) => Device {
                kind: DeviceType::Wifi,
                mode: match wifi.props.u32("Mode") {
                    MODE_AD_HOC => WifiMode::AdHoc,
                    MODE_INFRASTRUCTURE => WifiMode::Station,
                    3 => WifiMode::AccessPoint,
                    4 => WifiMode::Mesh,
                    _ => WifiMode::Unknown,
                },
                scanner_enabled: wifi.scanning,
                ..device
            },
            Kind::Wired(wired) => Device {
                kind: DeviceType::Wired,
                link_speed: wired.u32("Speed"),
                has_link: props.u32("InterfaceFlags") & CARRIER != 0,
                ..device
            },
        }
    }

    fn available_settings(&self) -> Vec<String> {
        let paths = self.props.get("AvailableConnections").and_then(Value::as_array);
        let paths = paths.map(|(_, paths)| paths).unwrap_or_default();
        paths.iter().filter_map(|path| Some(path.as_object_path()?.as_str().to_owned())).collect()
    }

    /// What there is now, whether it is shown or not.
    fn networks(&self, all: &AllSettings) -> BTreeMap<String, NetworkInfo> {
        // Which settings and access points each has.
        let mut networks: BTreeMap<String, (Vec<String>, Vec<&Props<Service>>)> = BTreeMap::new();
        for path in self.available_settings() {
            let Some(settings) = all.get(&path).filter(|settings| settings.loaded) else { continue };
            let ssid = match &self.kind {
                Kind::Wifi(_) => settings.ssid(),
                Kind::Wired(_) => Some(String::new()),
            };
            if let Some(ssid) = ssid {
                networks.entry(ssid).or_default().0.push(path);
            }
        }
        match &self.kind {
            Kind::Wired(_) => _ = networks.entry(String::new()).or_default(),
            Kind::Wifi(wifi) => {
                let joinable = |ap: &&Props<Service>| ap.is_ready() && ap.u32("Mode") == MODE_INFRASTRUCTURE;
                for access_point in wifi.access_points.values().filter(joinable) {
                    let ssid = access_point.get("Ssid").and_then(Value::as_bytes).unwrap_or_default();
                    if !ssid.is_empty() {
                        let ssid = String::from_utf8_lossy(ssid).into_owned();
                        networks.entry(ssid).or_default().1.push(access_point);
                    }
                }
            }
        }
        networks
            .into_iter()
            .map(|(ssid, (settings, access_points))| {
                let network = self.network(&ssid, all, settings, &access_points);
                (ssid, network)
            })
            .collect()
    }

    fn network(
        &self,
        ssid: &str,
        all: &AllSettings,
        settings: Vec<String>,
        access_points: &[&Props<Service>],
    ) -> NetworkInfo {
        let active = self.active.as_ref().filter(|active| active.props.is_ready());
        let active = active.map(|active| (active, active.props.path("Connection")));
        let active = match self.kind {
            Kind::Wifi(_) => active.filter(|(_, connection)| settings.contains(connection)),
            Kind::Wired(_) => active,
        };
        let state = active.as_ref().map_or(ConnectionState::Disconnected, |(active, _)| {
            ConnectionState::from_number(active.props.u32("State").into()).unwrap_or(ConnectionState::Unknown)
        });
        // The one in use, or the last that worked.
        let used = active.as_ref().and_then(|(_, connection)| settings.iter().find(|path| *path == connection));
        let last = || {
            let time = |path: &&String| setting(&all[*path].map, "connection", "timestamp").and_then(Value::as_u64);
            settings.iter().rev().max_by_key(|path| time(path).unwrap_or_default())
        };
        let reference = used.or_else(last).cloned();
        let mut shown = Network {
            connected: state == ConnectionState::Connected,
            known: !settings.is_empty(),
            state,
            state_changing: matches!(state, ConnectionState::Connecting | ConnectionState::Disconnecting),
            ..Network::default()
        };
        let mut access_point = None;
        let visible = match &self.kind {
            Kind::Wired(_) => {
                shown.name = self.props.str("Interface");
                self.props.u32("InterfaceFlags") & CARRIER != 0
            }
            Kind::Wifi(wifi) => {
                let strength = |ap: &Props<Service>| ap.get("Strength").and_then(Value::as_u8).unwrap_or_default();
                let used = wifi.props.path("ActiveAccessPoint");
                let best = access_points.iter().find(|ap| *ap.target.path == *used);
                let best = best.or_else(|| access_points.iter().rev().max_by_key(|ap| strength(ap)));
                shown.name = ssid.to_owned();
                shown.signal_strength = best.map_or(0.0, |ap| f64::from(strength(ap)) / 100.0);
                shown.security = match (best, &reference) {
                    (Some(ap), _) => Abilities {
                        device: wifi.props.u32("WirelessCapabilities"),
                        flags: ap.u32("Flags"),
                        wpa: ap.u32("WpaFlags"),
                        rsn: ap.u32("RsnFlags"),
                    }
                    .best_security(),
                    (None, Some(settings)) => security_of_settings(&all[settings].map),
                    (None, None) => WifiSecurity::Unknown,
                };
                access_point = best.map(|ap| ap.target.path.to_string());
                wifi.scanning || shown.connected || shown.known
            }
        };
        shown.nm_settings = settings;
        let reason = active.map(|(active, _)| active.reason);
        NetworkInfo { shown, visible, settings: reference, access_point, reason }
    }

    /// Asks for a scan now, or once NetworkManager would do it, and again after a while.
    fn scan(&mut self, bus: &mut Bus<Service>, path: &str) {
        let Kind::Wifi(wifi) = &mut self.kind else { return };
        let last = wifi.props.get("LastScan").and_then(Value::as_i64).and_then(|time| u64::try_from(time).ok());
        let since_last = last.map(|time| since_boot().saturating_sub(Duration::from_millis(time)));
        let since_request = wifi.last_request.map(|time| time.elapsed());
        let recent = |since: Option<Duration>| since.filter(|since| *since < SCAN_INTERVAL);
        let delay = match recent(since_last).or(recent(since_request)) {
            Some(since) => SCAN_INTERVAL - since,
            None => {
                let name = self.known.name.clone();
                let options = HashMap::<String, Value>::new();
                bus.call(&wifi.props.target.clone(), "RequestScan", &(options,), move |_, bus, reply| {
                    if let Err(error) = reply {
                        log!(bus.logger, MANAGER, Debug, "Failed to scan with {name}: {}", error_message(&error));
                    }
                });
                wifi.last_request = Some(Instant::now());
                SCAN_INTERVAL
            }
        };
        let path = path.to_owned();
        wifi.scan_timer = Some(bus.after(delay, move |state, bus| {
            if let Some(Some(device)) = state.devices.get_mut(&path) {
                device.scan(bus, &path);
            }
        }));
    }

    fn close(self, bus: &mut Bus<Service>) {
        self.props.close(bus);
        bus.unsubscribe(self.state_changes);
        if let Some(active) = self.active {
            active.close(bus);
        }
        match self.kind {
            Kind::Wired(props) => props.close(bus),
            Kind::Wifi(wifi) => {
                wifi.props.close(bus);
                wifi.access_points.into_values().for_each(|props| props.close(bus));
                wifi.subscriptions.into_iter().for_each(|id| bus.unsubscribe(id));
                if let Some(timer) = wifi.scan_timer {
                    bus.cancel(timer);
                }
            }
        }
    }
}

impl ActiveConnection {
    fn close(self, bus: &mut Bus<Service>) {
        self.props.close(bus);
        bus.unsubscribe(self.state_changes);
    }
}

/// The clock that NetworkManager tells the time of a scan with.
fn since_boot() -> Duration {
    let time = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
    Duration::new(time.tv_sec.unsigned_abs(), time.tv_nsec as u32)
}

struct Service {
    events: EventSender<NetworkEvent>,
    manager: Props<Self>,
    running: bool,
    known: Networking,
    /// None for those of a kind we have nothing to say about.
    devices: BTreeMap<String, Option<DeviceEntry>>,
    settings: AllSettings,
}

impl Service {
    fn new(bus: &mut Bus<Self>, events: EventSender<NetworkEvent>) -> Self {
        let manager = target(PATH, SERVICE);
        for (member, added) in [("DeviceAdded", true), ("DeviceRemoved", false)] {
            bus.subscribe(SignalRule::of(&manager, member), move |state, bus, message| {
                let Ok((path,)) = message.decode_body::<(ObjectPath,)>() else { return };
                if added {
                    state.add_device(bus, path.as_str());
                } else if state.devices.contains_key(path.as_str()) {
                    state.remove_device(bus, path.as_str());
                } else {
                    let path = quote(path.as_str());
                    log!(bus.logger, MANAGER, Warning, "Sent removal signal for {path} which is not registered.");
                }
            });
        }
        let manager =
            Props::unread(bus, manager, MANAGER_PROPERTIES, |state: &mut Self| Some(&mut state.manager), |_, _, _| {});
        bus.follow_name(
            SERVICE,
            |_, bus| {
                log!(bus.logger, NETWORK, Warning, "NetworkManager is not running. Networks will show once it is.");
            },
            |state, bus, running| {
                state.running = running;
                if running {
                    state.manager.read_all(bus);
                    state.list_devices(bus);
                } else {
                    state.manager.reset();
                    for path in state.devices.keys().cloned().collect::<Vec<_>>() {
                        state.remove_device(bus, &path);
                    }
                }
            },
        );
        Self {
            events,
            manager,
            running: false,
            known: Networking::default(),
            devices: BTreeMap::new(),
            settings: BTreeMap::new(),
        }
    }

    fn list_devices(&mut self, bus: &mut Bus<Self>) {
        bus.call_for(&target(PATH, SERVICE), "GetAllDevices", &(), |state, bus, devices| match devices {
            Ok(devices) => {
                let devices: Vec<ObjectPath> = devices;
                devices.iter().for_each(|path| state.add_device(bus, path.as_str()));
            }
            Err(error) => {
                log!(bus.logger, MANAGER, Warning, "Failed to get devices: {}", error_message(&error));
            }
        });
    }

    fn add_device(&mut self, bus: &mut Bus<Self>, path: &str) {
        if self.devices.contains_key(path) {
            return;
        }
        self.devices.insert(path.to_owned(), None);
        let path = path.to_owned();
        bus.get_property(&target(&path, DEVICE_INTERFACE), "DeviceType", move |state, bus, kind| {
            // It may have been removed since.
            if !matches!(state.devices.get(&path), Some(None)) {
                return;
            }
            let kind = match kind {
                Ok(kind) => kind,
                Err(error) => {
                    log!(bus.logger, MANAGER, Warning, "Failed to get device type: {}", error_message(&error));
                    state.devices.remove(&path);
                    return;
                }
            };
            let kind = match kind.as_u32() {
                Some(1) => Kind::Wired(Self::follow_wired(bus, &path)),
                Some(2) => Kind::Wifi(Self::follow_wifi(bus, &path)),
                _ => {
                    let path = quote(&path);
                    log!(bus.logger, MANAGER, Debug, "Ignoring registration of unsupported device: {path}");
                    return;
                }
            };
            log!(bus.logger, MANAGER, Debug, "Device added: {}", quote(&path));
            let device = Self::follow_device(bus, &path, kind);
            state.devices.insert(path, Some(device));
        });
    }

    fn follow_device(bus: &mut Bus<Self>, path: &str, kind: Kind) -> DeviceEntry {
        let target = target(path, DEVICE_INTERFACE);
        let (key, changed) = (path.to_owned(), path.to_owned());
        let props = Props::follow(
            bus,
            target.clone(),
            DEVICE_PROPERTIES,
            move |state| Some(&mut state.devices.get_mut(&key)?.as_mut()?.props),
            move |state, bus, event| {
                if event != PropsEvent::Failed {
                    state.update_active(bus, &changed);
                    state.update_settings(bus);
                }
            },
        );
        let key = path.to_owned();
        let state_changes = bus.subscribe(SignalRule::of(&target, "StateChanged"), move |state, _, message| {
            if let Ok((DEVICE_FAILED, _, reason)) = message.decode_body::<(u32, u32, u32)>()
                && let Some(Some(device)) = state.devices.get_mut(&key)
            {
                device.last_fail = reason;
            }
        });
        DeviceEntry {
            kind,
            props,
            state_changes,
            active: None,
            last_fail: 0,
            reasons: BTreeMap::new(),
            known: Device::default(),
            announced: false,
            shown: BTreeMap::new(),
        }
    }

    fn follow_wired(bus: &mut Bus<Self>, path: &str) -> Props<Self> {
        let key = path.to_owned();
        Props::follow(
            bus,
            target(path, WIRED_INTERFACE),
            WIRED_PROPERTIES,
            move |state| match &mut state.devices.get_mut(&key)?.as_mut()?.kind {
                Kind::Wired(props) => Some(props),
                Kind::Wifi(_) => None,
            },
            |_, _, _| {},
        )
    }

    fn wifi(&mut self, path: &str) -> Option<&mut Wifi> {
        match &mut self.devices.get_mut(path)?.as_mut()?.kind {
            Kind::Wifi(wifi) => Some(wifi),
            Kind::Wired(_) => None,
        }
    }

    fn follow_wifi(bus: &mut Bus<Self>, path: &str) -> Wifi {
        let target = target(path, WIRELESS_INTERFACE);
        let subscriptions = [("AccessPointAdded", true), ("AccessPointRemoved", false)].map(|(member, added)| {
            let device = path.to_owned();
            bus.subscribe(SignalRule::of(&target, member), move |state, bus, message| {
                let Ok((path,)) = message.decode_body::<(ObjectPath,)>() else { return };
                if added {
                    state.add_access_point(bus, &device, path.as_str());
                } else if let Some(wifi) = state.wifi(&device)
                    && let Some(props) = wifi.access_points.remove(path.as_str())
                {
                    props.close(bus);
                }
            })
        });
        let device = path.to_owned();
        bus.call_for(&target, "GetAllAccessPoints", &(), move |state, bus, access_points| match access_points {
            Ok(access_points) => {
                let access_points: Vec<ObjectPath> = access_points;
                access_points.iter().for_each(|path| state.add_access_point(bus, &device, path.as_str()));
            }
            Err(error) => {
                log!(bus.logger, MANAGER, Warning, "Failed to get all access points: {}", error_message(&error));
            }
        });
        let key = path.to_owned();
        let props = Props::follow(
            bus,
            target,
            WIRELESS_PROPERTIES,
            move |state| Some(&mut state.wifi(&key)?.props),
            |_, _, _| {},
        );
        Wifi {
            props,
            access_points: BTreeMap::new(),
            subscriptions,
            scanning: false,
            scan_timer: None,
            last_request: None,
        }
    }

    fn add_access_point(&mut self, bus: &mut Bus<Self>, device: &str, path: &str) {
        let Some(wifi) = self.wifi(device) else { return };
        if !wifi.access_points.contains_key(path) {
            let (device, key) = (device.to_owned(), path.to_owned());
            let props = Props::follow(
                bus,
                target(path, ACCESS_POINT_INTERFACE),
                ACCESS_POINT_PROPERTIES,
                move |state| state.wifi(&device)?.access_points.get_mut(&key),
                |_, _, _| {},
            );
            wifi.access_points.insert(path.to_owned(), props);
        }
    }

    fn remove_device(&mut self, bus: &mut Bus<Self>, path: &str) {
        let Some(Some(device)) = self.devices.remove(path) else { return };
        log!(bus.logger, MANAGER, Debug, "Device removed: {}", quote(path));
        for ssid in device.shown.keys() {
            let id = NetworkId { device: path.to_owned(), ssid: ssid.clone() };
            self.events.send(NetworkEvent::NetworkRemoved(id));
        }
        if device.announced {
            self.events.send(NetworkEvent::DeviceRemoved(path.to_owned()));
        }
        device.close(bus);
        self.update_settings(bus);
    }

    /// Follows the connection that a device has now.
    fn update_active(&mut self, bus: &mut Bus<Self>, device_path: &str) {
        let Some(Some(device)) = self.devices.get_mut(device_path) else { return };
        let path = Some(device.props.path("ActiveConnection")).filter(|path| !matches!(&**path, "" | "/"));
        if device.active.as_ref().map(|active| &active.path) == path.as_ref() {
            return;
        }
        if let Some(active) = device.active.take() {
            active.close(bus);
        }
        let Some(path) = path else { return };
        let target = target(&path, ACTIVE_INTERFACE);
        let key = device_path.to_owned();
        let props = Props::follow(
            bus,
            target.clone(),
            ACTIVE_PROPERTIES,
            move |state| Some(&mut state.devices.get_mut(&key)?.as_mut()?.active.as_mut()?.props),
            |_, _, _| {},
        );
        let key = device_path.to_owned();
        let state_changes = bus.subscribe(SignalRule::of(&target, "StateChanged"), move |state, _, message| {
            if let Ok((_, reason)) = message.decode_body::<(u32, u32)>()
                && let Some(Some(device)) = state.devices.get_mut(&key)
                && let Some(active) = &mut device.active
            {
                active.reason = reason;
            }
        });
        device.active = Some(ActiveConnection { path, props, state_changes, reason: 0 });
    }

    /// Follows the settings profiles that any device could use.
    fn update_settings(&mut self, bus: &mut Bus<Self>) {
        let wanted: BTreeSet<_> =
            self.devices.values().flatten().flat_map(|device| device.available_settings()).collect();
        for path in &wanted {
            if self.settings.contains_key(path) {
                continue;
            }
            let target = target(path, SETTINGS_INTERFACE);
            let key = path.clone();
            let updates = bus.subscribe(SignalRule::of(&target, "Updated"), move |state, bus, _| {
                state.load_settings(bus, &key);
            });
            let entry =
                SettingsEntry { target, updates, map: SettingsMap::new(), loaded: false, fresh: false, known: None };
            self.settings.insert(path.clone(), entry);
            self.load_settings(bus, path);
        }
        let gone: Vec<_> = self.settings.keys().filter(|path| !wanted.contains(*path)).cloned().collect();
        for path in gone {
            // Its networks lose it first.
            let entry = self.settings.remove(&path);
            self.show_networks();
            if let Some(entry) = entry {
                bus.unsubscribe(entry.updates);
                if entry.known.is_some() {
                    self.events.send(NetworkEvent::SettingsRemoved(path));
                }
            }
        }
    }

    fn load_settings(&mut self, bus: &mut Bus<Self>, path: &str) {
        let Some(entry) = self.settings.get(path) else { return };
        let key = path.to_owned();
        bus.call_for(&entry.target.clone(), "GetSettings", &(), move |state, bus, settings| {
            match (settings, state.settings.get_mut(&key)) {
                (Ok((settings,)), Some(entry)) => {
                    entry.map = settings;
                    entry.loaded = true;
                    entry.fresh = true;
                }
                (Err(error), Some(_)) => {
                    let (path, error) = (quote(&key), error_message(&error));
                    log!(bus.logger, NETWORK, Warning, "Failed to get settings for {path}: {error}");
                }
                (_, None) => {}
            }
        });
    }

    fn forget_settings(&mut self, bus: &mut Bus<Self>, path: &str) {
        let Some(settings) = self.settings.get(path) else { return };
        let path = quote(path);
        bus.call(&settings.target.clone(), "Delete", &(), move |_, bus, reply| match reply {
            Err(error) => {
                log!(bus.logger, NETWORK, Warning, "Failed to forget {path}: {}", error_message(&error));
            }
            Ok(_) => log!(bus.logger, NETWORK, Debug, "Deleted {path}"),
        });
    }

    fn activate(&mut self, bus: &mut Bus<Self>, settings: &str, device: &str) {
        let body = (object(settings), object(device), object("/"));
        bus.call(&target(PATH, SERVICE), "ActivateConnection", &body, |_, bus, reply| {
            if let Err(error) = reply {
                log!(bus.logger, MANAGER, Warning, "Failed to activate connection: {}", error_message(&error));
            }
        });
    }

    fn add_and_activate(
        &mut self,
        bus: &mut Bus<Self>,
        settings: SettingsMap,
        device: &str,
        access_point: Option<&str>,
    ) {
        let body = (settings, object(device), object(access_point.unwrap_or("/")));
        bus.call(&target(PATH, SERVICE), "AddAndActivateConnection", &body, |_, bus, reply| {
            if let Err(error) = reply {
                let error = error_message(&error);
                log!(bus.logger, MANAGER, Warning, "Failed to add and activate connection: {error}");
            }
        });
    }

    fn show_networks(&mut self) {
        for (path, device) in &mut self.devices {
            let Some(device) = device.as_mut().filter(|device| device.announced) else { continue };
            let id = |ssid: &str| NetworkId { device: path.clone(), ssid: ssid.to_owned() };
            let mut networks = device.networks(&self.settings);
            device.reasons.retain(|ssid, _| networks.contains_key(ssid));
            let mut failed = Vec::new();
            for (ssid, network) in &networks {
                let reason = network.reason.unwrap_or_default();
                let known = device.reasons.insert(ssid.clone(), reason);
                if reason == REASON_DEVICE_DISCONNECTED && known != Some(reason) {
                    failed.push(ssid.clone());
                }
            }
            networks.retain(|_, network| network.visible);
            device.shown.retain(|ssid, _| {
                let stays = networks.contains_key(ssid);
                if !stays {
                    self.events.send(NetworkEvent::NetworkRemoved(id(ssid)));
                }
                stays
            });
            for (ssid, network) in networks {
                match device.shown.get(&ssid) {
                    None => {
                        _ = self.events.send(NetworkEvent::NetworkAdded(id(&ssid), Box::new(network.shown.clone())))
                    }
                    Some(known) => {
                        for change in known.changes_to(&network.shown) {
                            self.events.send(NetworkEvent::NetworkChanged(id(&ssid), change));
                        }
                    }
                }
                device.shown.insert(ssid, network.shown);
            }
            let reason = match device.last_fail {
                7 => FailReason::NoSecrets,
                8 => FailReason::WifiClientDisconnected,
                10 => FailReason::WifiClientFailed,
                11 => FailReason::WifiAuthTimeout,
                53 => FailReason::WifiNetworkLost,
                _ => continue,
            };
            for ssid in failed {
                self.events.send(NetworkEvent::ConnectionFailed(id(&ssid), reason));
            }
        }
    }
}

impl State for Service {
    fn settle(&mut self, _: &mut Bus<Self>) {
        let manager = &self.manager;
        let now = Networking {
            backend: if self.running { Backend::NetworkManager } else { Backend::None },
            wifi_enabled: manager.bool("WirelessEnabled"),
            wifi_hardware_enabled: manager.bool("WirelessHardwareEnabled"),
            can_check_connectivity: manager.bool("ConnectivityCheckAvailable"),
            connectivity_check_enabled: manager.bool("ConnectivityCheckEnabled"),
            connectivity: Connectivity::from_number(manager.u32("Connectivity").into())
                .unwrap_or(Connectivity::Unknown),
        };
        for change in self.known.changes_to(&now) {
            self.events.send(NetworkEvent::Changed(change));
        }
        self.known = now;
        for (path, settings) in self.settings.iter_mut().filter(|(_, settings)| settings.fresh) {
            let now = settings.read();
            match &settings.known {
                None => _ = self.events.send(NetworkEvent::SettingsAdded(path.clone(), now.clone())),
                Some(known) => {
                    for change in known.changes_to(&now) {
                        self.events.send(NetworkEvent::SettingsChanged(path.clone(), change));
                    }
                }
            }
            settings.known = Some(now);
            settings.fresh = false;
        }
        for (path, device) in &mut self.devices {
            let Some(device) = device.as_mut().filter(|device| device.announced || device.is_ready()) else { continue };
            let now = device.read();
            if device.announced {
                for change in device.known.changes_to(&now) {
                    self.events.send(NetworkEvent::DeviceChanged(path.clone(), change));
                }
            } else {
                self.events.send(NetworkEvent::DeviceAdded(path.clone(), Box::new(now.clone())));
                device.announced = true;
            }
            device.known = now;
        }
        self.show_networks();
    }
}
