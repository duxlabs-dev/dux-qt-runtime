//! Bluetooth adapters and devices, from BlueZ.
//!
//! Ported from src/bluetooth/{bluez,adapter,device}.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::Receiver;

use crate::dbus::{
    Bus, BusKind, ObjectPath, Prop, Props, Remote, SignalRule, State, Target, Value, error_text, required, spawn,
};
use crate::env::Env;
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::service::{EventSender, Waker, channel, named_enum, observed};

const BLUETOOTH: Category = Category::new("quickshell.bluetooth", Level::Warning);
const ADAPTER: Category = Category::new("quickshell.bluetooth.adapter", Level::Warning);
const DEVICE: Category = Category::new("quickshell.bluetooth.device", Level::Warning);

const SERVICE: &str = "org.bluez";
const OBJECT_MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
const ADAPTER_INTERFACE: &str = "org.bluez.Adapter1";
const DEVICE_INTERFACE: &str = "org.bluez.Device1";
const BATTERY_INTERFACE: &str = "org.bluez.Battery1";

named_enum! {
    pub enum AdapterState: u8 {
        Disabled = 0 => "Disabled",
        Enabled = 1 => "Enabled",
        Enabling = 2 => "Enabling",
        Disabling = 3 => "Disabling",
        /// By rfkill.
        Blocked = 4 => "Blocked",
    }
}

named_enum! {
    pub enum DeviceState: u8 {
        Disconnected = 0 => "Disconnected",
        Connected = 1 => "Connected",
        Disconnecting = 2 => "Disconnecting",
        Connecting = 3 => "Connecting",
    }
}

fn adapter_state(value: &Value) -> Option<AdapterState> {
    match value.as_str()? {
        "off" => Some(AdapterState::Disabled),
        "on" => Some(AdapterState::Enabled),
        "off-enabling" => Some(AdapterState::Enabling),
        "on-disabling" => Some(AdapterState::Disabling),
        "off-blocked" => Some(AdapterState::Blocked),
        _ => None,
    }
}

observed! {
    pub struct Adapter / AdapterChange {
        name / Name: String = String::new(),
        enabled / Enabled: bool = false,
        state / State: AdapterState = AdapterState::Disabled,
        discoverable / Discoverable: bool = false,
        /// In seconds, 0 for never.
        discoverable_timeout / DiscoverableTimeout: u32 = 0,
        /// Looking for devices.
        discovering / Discovering: bool = false,
        pairable / Pairable: bool = false,
        /// In seconds, 0 for never.
        pairable_timeout / PairableTimeout: u32 = 0,
    }
}

observed! {
    pub struct Device / DeviceChange {
        address / Address: String = String::new(),
        /// The name it gives itself.
        device_name / DeviceName: String = String::new(),
        /// The name the user gave it, or its own.
        name / Name: String = String::new(),
        icon / Icon: String = String::new(),
        connected / Connected: bool = false,
        state / State: DeviceState = DeviceState::Disconnected,
        paired / Paired: bool = false,
        bonded / Bonded: bool = false,
        pairing / Pairing: bool = false,
        trusted / Trusted: bool = false,
        blocked / Blocked: bool = false,
        wake_allowed / WakeAllowed: bool = false,
        battery_available / BatteryAvailable: bool = false,
        /// From 0 to 1.
        battery / Battery: f64 = 0.0,
        /// The object path of its adapter.
        adapter / Adapter: String = String::new(),
    }
}

/// Adapters and devices go by their object path. The id of an adapter is the last part of it.
#[derive(Clone, Debug, PartialEq)]
pub enum BluetoothEvent {
    AdapterAdded(String, Adapter),
    AdapterRemoved(String),
    AdapterChanged(String, AdapterChange),
    DefaultAdapterChanged(Option<String>),
    DeviceAdded(String, Box<Device>),
    DeviceRemoved(String),
    DeviceChanged(String, DeviceChange),
}

/// The service, until dropped.
pub struct Bluetooth {
    remote: Remote<Service>,
    events: Receiver<BluetoothEvent>,
}

impl Bluetooth {
    pub fn start(env: &Env, logger: &Logger, waker: Waker) -> Self {
        let (sender, events) = channel(waker);
        let remote = spawn(
            "dux-bluetooth",
            BusKind::System,
            env,
            logger,
            |bus| Service::new(bus, sender),
            |logger| {
                log!(logger, BLUETOOTH, Warning, "Could not connect to DBus. Bluetooth integration is not available.");
            },
        );
        Self { remote, events }
    }

    pub fn drain(&self) -> impl Iterator<Item = BluetoothEvent> {
        self.events.try_iter()
    }

    fn adapter(&self, path: &str, command: impl FnOnce(&mut AdapterEntry, &mut Bus<Service>) + Send + 'static) {
        let path = path.to_owned();
        self.remote.run(move |state, bus| {
            if let Some(adapter) = state.adapters.get_mut(&path) {
                command(adapter, bus);
            }
        });
    }

    fn device(&self, path: &str, command: impl FnOnce(&mut DeviceEntry, &mut Bus<Service>) + Send + 'static) {
        let path = path.to_owned();
        self.remote.run(move |state, bus| {
            if let Some(device) = state.devices.get_mut(&path) {
                command(device, bus);
            }
        });
    }

    pub fn set_enabled(&self, adapter: &str, enabled: bool) {
        self.adapter(adapter, move |adapter, bus| {
            if enabled && adapter.known.state == AdapterState::Blocked {
                log!(bus.logger, ADAPTER, Critical, "Cannot enable adapter because it is blocked by rfkill.");
            } else {
                adapter.props.set(bus, "Powered", enabled.into());
            }
        });
    }

    pub fn set_discoverable(&self, adapter: &str, discoverable: bool) {
        self.adapter(adapter, move |adapter, bus| adapter.props.set(bus, "Discoverable", discoverable.into()));
    }

    pub fn set_discoverable_timeout(&self, adapter: &str, seconds: u32) {
        self.adapter(adapter, move |adapter, bus| adapter.props.set(bus, "DiscoverableTimeout", seconds.into()));
    }

    pub fn set_discovering(&self, adapter: &str, discovering: bool) {
        self.adapter(adapter, move |adapter, bus| {
            if discovering == adapter.known.discovering {
                return;
            }
            let (method, what) = if discovering { ("StartDiscovery", "start") } else { ("StopDiscovery", "stop") };
            let target = adapter.props.target.clone();
            bus.call(&target.clone(), method, &(), move |_, bus, reply| {
                if let Err(error) = reply {
                    let (path, error) = (&target.path, error_text(&error));
                    log!(bus.logger, ADAPTER, Warning, "Failed to {what} discovery on adapter {path}: {error}");
                }
            });
        });
    }

    pub fn set_pairable(&self, adapter: &str, pairable: bool) {
        self.adapter(adapter, move |adapter, bus| adapter.props.set(bus, "Pairable", pairable.into()));
    }

    pub fn set_pairable_timeout(&self, adapter: &str, seconds: u32) {
        self.adapter(adapter, move |adapter, bus| adapter.props.set(bus, "PairableTimeout", seconds.into()));
    }

    pub fn set_connected(&self, device: &str, connected: bool) {
        self.device(device, move |device, bus| {
            if connected != device.props.bool("Connected") {
                device.request_connected(bus, connected);
            }
        });
    }

    pub fn connect(&self, device: &str) {
        self.device(device, |device, bus| device.request_connected(bus, true));
    }

    pub fn disconnect(&self, device: &str) {
        self.device(device, |device, bus| device.request_connected(bus, false));
    }

    pub fn set_trusted(&self, device: &str, trusted: bool) {
        self.device(device, move |device, bus| device.props.set(bus, "Trusted", trusted.into()));
    }

    pub fn set_blocked(&self, device: &str, blocked: bool) {
        self.device(device, move |device, bus| device.props.set(bus, "Blocked", blocked.into()));
    }

    pub fn set_name(&self, device: &str, name: &str) {
        let name = Value::from(name);
        self.device(device, move |device, bus| device.props.set(bus, "Alias", name));
    }

    pub fn set_wake_allowed(&self, device: &str, allowed: bool) {
        self.device(device, move |device, bus| device.props.set(bus, "WakeAllowed", allowed.into()));
    }

    pub fn pair(&self, device: &str) {
        self.device(device, |device, bus| {
            if device.props.bool("Paired") || device.pairing {
                let already = if device.pairing { "pairing" } else { "paired" };
                log!(bus.logger, DEVICE, Critical, "Device {} is already {already}", device.props.target.path);
                return;
            }
            device.pairing = true;
            device.call(bus, "Pair", "pair with", |device, _| device.pairing = false);
        });
    }

    pub fn cancel_pair(&self, device: &str) {
        self.device(device, |device, bus| {
            if device.pairing {
                device.call(bus, "CancelPairing", "cancel pairing with", |device, _| device.pairing = false);
            } else {
                log!(bus.logger, DEVICE, Critical, "Device {} is not currently pairing", device.props.target.path);
            }
        });
    }

    /// Unpairs a device and forgets that it was ever seen.
    pub fn forget(&self, device: &str) {
        let path = device.to_owned();
        self.remote.run(move |state, bus| {
            let Some(device) = state.devices.get(&path) else { return };
            let adapter = device.props.path("Adapter");
            let (Some(adapter), Ok(object)) = (state.adapters.get(&adapter), ObjectPath::new(path.as_str())) else {
                log!(bus.logger, DEVICE, Critical, "Could not find adapter for path {adapter} to forget from");
                return;
            };
            bus.call(&adapter.props.target, "RemoveDevice", &(object,), move |_, bus, reply| {
                if let Err(error) = reply {
                    log!(bus.logger, ADAPTER, Warning, "Failed to remove device {path}: {}", error_text(&error));
                }
            });
        });
    }
}

const ADAPTER_PROPERTIES: &[Prop] = &[
    required("Alias", "s"),
    required("Powered", "b"),
    required("PowerState", "s").checked(|value| adapter_state(value).is_some()),
    required("Discoverable", "b"),
    required("DiscoverableTimeout", "u"),
    required("Discovering", "b"),
    required("Pairable", "b"),
    required("PairableTimeout", "u"),
];

const DEVICE_PROPERTIES: &[Prop] = &[
    required("Address", "s"),
    required("Name", "s"),
    required("Alias", "s"),
    required("Connected", "b"),
    required("Paired", "b"),
    required("Bonded", "b"),
    required("Trusted", "b"),
    required("Blocked", "b"),
    required("WakeAllowed", "b"),
    required("Icon", "s"),
    required("Adapter", "o"),
];

const BATTERY_PROPERTIES: &[Prop] = &[required("Percentage", "y")];

struct AdapterEntry {
    props: Props<Service>,
    known: Adapter,
    announced: bool,
}

struct DeviceEntry {
    props: Props<Service>,
    battery: Option<Props<Service>>,
    /// Shows what was asked for until the connection changes or can't.
    state: DeviceState,
    was_connected: bool,
    pairing: bool,
    known: Device,
    announced: bool,
}

impl DeviceEntry {
    fn call(
        &self,
        bus: &mut Bus<Service>,
        method: &'static str,
        what: &'static str,
        done: impl FnOnce(&mut DeviceEntry, bool) + 'static,
    ) {
        let target = self.props.target.clone();
        bus.call(&target.clone(), method, &(), move |state, bus, reply| {
            if let Err(error) = &reply {
                let (path, error) = (&target.path, error_text(error));
                log!(bus.logger, DEVICE, Warning, "Failed to {what} device {path}: {error}");
            }
            if let Some(device) = state.devices.get_mut(&*target.path) {
                done(device, reply.is_ok());
            }
        });
    }

    fn request_connected(&mut self, bus: &mut Bus<Service>, connect: bool) {
        let connected = self.props.bool("Connected");
        let (transition, method, what) = if connect {
            (DeviceState::Connecting, "Connect", "connect to")
        } else {
            (DeviceState::Disconnecting, "Disconnect", "disconnect from")
        };
        if connect == connected || self.state == transition {
            let state = if connect == connected { settled_state(connected) } else { transition };
            let state = state.name().to_lowercase();
            log!(bus.logger, DEVICE, Critical, "Device {} is already {state}", self.props.target.path);
            return;
        }
        self.state = transition;
        self.call(bus, method, what, |device, succeeded| {
            if !succeeded {
                device.state = settled_state(device.props.bool("Connected"));
            }
        });
    }

    fn read(&self) -> Device {
        let props = &self.props;
        let battery = self.battery.as_ref().and_then(|props| props.get("Percentage")?.as_u8());
        Device {
            address: props.str("Address"),
            device_name: props.str("Name"),
            name: props.str("Alias"),
            icon: props.str("Icon"),
            connected: props.bool("Connected"),
            state: self.state,
            paired: props.bool("Paired"),
            bonded: props.bool("Bonded"),
            pairing: self.pairing,
            trusted: props.bool("Trusted"),
            blocked: props.bool("Blocked"),
            wake_allowed: props.bool("WakeAllowed"),
            battery_available: self.battery.is_some(),
            battery: f64::from(battery.unwrap_or_default()) * 0.01,
            adapter: props.path("Adapter"),
        }
    }
}

fn settled_state(connected: bool) -> DeviceState {
    if connected { DeviceState::Connected } else { DeviceState::Disconnected }
}

type Interfaces = HashMap<String, HashMap<String, Value>>;

struct Service {
    events: EventSender<BluetoothEvent>,
    adapters: BTreeMap<String, AdapterEntry>,
    devices: BTreeMap<String, DeviceEntry>,
    default_adapter: Option<String>,
}

impl Service {
    fn new(bus: &mut Bus<Self>, events: EventSender<BluetoothEvent>) -> Self {
        let manager = Target::new(SERVICE, "/", OBJECT_MANAGER);
        bus.subscribe(SignalRule::of(&manager, "InterfacesAdded"), |state, bus, message| {
            if let Ok((path, interfaces)) = message.decode_body::<(ObjectPath, Interfaces)>() {
                state.add_interfaces(bus, path.as_str(), interfaces);
            }
        });
        bus.subscribe(SignalRule::of(&manager, "InterfacesRemoved"), |state, bus, message| {
            if let Ok((path, interfaces)) = message.decode_body::<(ObjectPath, Vec<String>)>() {
                state.remove_interfaces(bus, path.as_str(), &interfaces);
            }
        });
        bus.follow_name(
            SERVICE,
            |_, bus| {
                log!(bus.logger, BLUETOOTH, Debug, "BlueZ is not running. Bluetooth integration will work once it is.");
            },
            |state, bus, running| if running { state.connect(bus) } else { state.clear(bus) },
        );
        Self { events, adapters: BTreeMap::new(), devices: BTreeMap::new(), default_adapter: None }
    }

    fn connect(&mut self, bus: &mut Bus<Self>) {
        let manager = Target::new(SERVICE, "/", OBJECT_MANAGER);
        bus.call_for(&manager, "GetManagedObjects", &(), |state, bus, objects| match objects {
            Ok(objects) => {
                let objects: BTreeMap<ObjectPath, Interfaces> = objects;
                for (path, interfaces) in objects {
                    state.add_interfaces(bus, path.as_str(), interfaces);
                }
            }
            Err(error) => {
                log!(bus.logger, BLUETOOTH, Warning, "Failed to get managed objects: {}", error_text(&error));
            }
        });
    }

    fn clear(&mut self, bus: &mut Bus<Self>) {
        for path in self.devices.keys().cloned().collect::<Vec<_>>() {
            self.remove_device(bus, &path);
        }
        for path in self.adapters.keys().cloned().collect::<Vec<_>>() {
            self.remove_adapter(bus, &path);
        }
    }

    fn add_interfaces(&mut self, bus: &mut Bus<Self>, path: &str, mut interfaces: Interfaces) {
        if let Some(properties) = interfaces.remove(ADAPTER_INTERFACE) {
            let entry = self.adapters.entry(path.to_owned()).or_insert_with(|| {
                let key = path.to_owned();
                let props = Props::unread(
                    bus,
                    Target::new(SERVICE, path, ADAPTER_INTERFACE),
                    ADAPTER_PROPERTIES,
                    move |state| state.adapters.get_mut(&key).map(|entry| &mut entry.props),
                    |_, _, _| {},
                );
                AdapterEntry { props, known: Adapter::default(), announced: false }
            });
            entry.props.update(properties, &bus.logger);
            // These may be from before the end of a change of power, which was told before we listened.
            entry.props.read_all(bus);
        }
        if let Some(properties) = interfaces.remove(DEVICE_INTERFACE) {
            let entry = self.devices.entry(path.to_owned()).or_insert_with(|| {
                let key = path.to_owned();
                let props = Props::unread(
                    bus,
                    Target::new(SERVICE, path, DEVICE_INTERFACE),
                    DEVICE_PROPERTIES,
                    move |state| state.devices.get_mut(&key).map(|entry| &mut entry.props),
                    |_, _, _| {},
                );
                DeviceEntry {
                    props,
                    battery: None,
                    state: DeviceState::Disconnected,
                    was_connected: false,
                    pairing: false,
                    known: Device::default(),
                    announced: false,
                }
            });
            entry.props.update(properties, &bus.logger);
        }
        if let Some(properties) = interfaces.remove(BATTERY_INTERFACE)
            && let Some(device) = self.devices.get_mut(path)
        {
            let battery = device.battery.get_or_insert_with(|| {
                let key = path.to_owned();
                Props::unread(
                    bus,
                    Target::new(SERVICE, path, BATTERY_INTERFACE),
                    BATTERY_PROPERTIES,
                    move |state| state.devices.get_mut(&key)?.battery.as_mut(),
                    |_, _, _| {},
                )
            });
            battery.update(properties, &bus.logger);
        }
    }

    fn remove_interfaces(&mut self, bus: &mut Bus<Self>, path: &str, interfaces: &[String]) {
        let removed = |name| interfaces.iter().any(|interface| interface == name);
        if removed(ADAPTER_INTERFACE) {
            self.remove_adapter(bus, path);
        }
        if removed(DEVICE_INTERFACE) {
            self.remove_device(bus, path);
        } else if removed(BATTERY_INTERFACE)
            && let Some(battery) = self.devices.get_mut(path).and_then(|device| device.battery.take())
        {
            battery.close(bus);
        }
    }

    fn remove_adapter(&mut self, bus: &mut Bus<Self>, path: &str) {
        let Some(entry) = self.adapters.remove(path) else { return };
        entry.props.close(bus);
        if entry.announced {
            // Whoever hears that it is gone should not still have it as the default.
            self.update_default();
            self.events.send(BluetoothEvent::AdapterRemoved(path.to_owned()));
        }
    }

    fn remove_device(&mut self, bus: &mut Bus<Self>, path: &str) {
        let Some(entry) = self.devices.remove(path) else { return };
        entry.props.close(bus);
        if let Some(battery) = entry.battery {
            battery.close(bus);
        }
        if entry.announced {
            self.events.send(BluetoothEvent::DeviceRemoved(path.to_owned()));
        }
    }

    /// The default is the first there was, for as long as it is there.
    fn update_default(&mut self) {
        if self.default_adapter.as_ref().is_some_and(|path| self.adapters.contains_key(path)) {
            return;
        }
        let first = self.adapters.keys().next().cloned();
        if first != self.default_adapter {
            self.default_adapter = first.clone();
            self.events.send(BluetoothEvent::DefaultAdapterChanged(first));
        }
    }
}

impl State for Service {
    fn settle(&mut self, _: &mut Bus<Self>) {
        for (path, entry) in &mut self.adapters {
            let props = &entry.props;
            let adapter = Adapter {
                name: props.str("Alias"),
                enabled: props.bool("Powered"),
                state: props.get("PowerState").and_then(adapter_state).unwrap_or(AdapterState::Disabled),
                discoverable: props.bool("Discoverable"),
                discoverable_timeout: props.u32("DiscoverableTimeout"),
                discovering: props.bool("Discovering"),
                pairable: props.bool("Pairable"),
                pairable_timeout: props.u32("PairableTimeout"),
            };
            if entry.announced {
                for change in entry.known.changes_to(&adapter) {
                    self.events.send(BluetoothEvent::AdapterChanged(path.clone(), change));
                }
            } else {
                entry.announced = true;
                self.events.send(BluetoothEvent::AdapterAdded(path.clone(), adapter.clone()));
            }
            entry.known = adapter;
        }
        self.update_default();
        for (path, entry) in &mut self.devices {
            let connected = entry.props.bool("Connected");
            if connected != entry.was_connected {
                entry.was_connected = connected;
                entry.state = settled_state(connected);
            }
            let device = entry.read();
            if entry.announced {
                for change in entry.known.changes_to(&device) {
                    self.events.send(BluetoothEvent::DeviceChanged(path.clone(), change));
                }
            } else {
                entry.announced = true;
                self.events.send(BluetoothEvent::DeviceAdded(path.clone(), Box::new(device.clone())));
            }
            entry.known = device;
        }
    }
}
