//! Batteries and other power devices, from UPower.
//!
//! Ported from src/services/upower/{core,device}.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;

use crate::dbus::{
    Bus, BusKind, ObjectPath, Prop, Props, Remote, SignalRule, State, Target, Value, error_text, required, spawn,
};
use crate::env::Env;
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::qt::text::quote;
use crate::service::{EventSender, Waker, channel, named_enum, observed};

const UPOWER: Category = Category::new("quickshell.service.upower", Level::Warning);

const SERVICE: &str = "org.freedesktop.UPower";
const PATH: &str = "/org/freedesktop/UPower";
const DEVICE: &str = "org.freedesktop.UPower.Device";

named_enum! {
    pub enum DeviceState: u8 {
        Unknown = 0 => "Unknown",
        Charging = 1 => "Charging",
        Discharging = 2 => "Discharging",
        Empty = 3 => "Empty",
        FullyCharged = 4 => "Fully Charged",
        /// Waiting to be charged after it was plugged in.
        PendingCharge = 5 => "Pending Charge",
        /// Waiting to be discharged after it was unplugged.
        PendingDischarge = 6 => "Pending Discharge",
    }
}

named_enum! {
    pub enum DeviceType: u8 {
        Unknown = 0 => "Unknown",
        LinePower = 1 => "Line Power",
        Battery = 2 => "Battery",
        Ups = 3 => "Ups",
        Monitor = 4 => "Monitor",
        Mouse = 5 => "Mouse",
        Keyboard = 6 => "Keyboard",
        Pda = 7 => "Pda",
        Phone = 8 => "Phone",
        MediaPlayer = 9 => "Media Player",
        Tablet = 10 => "Tablet",
        Computer = 11 => "Computer",
        GamingInput = 12 => "Gaming Input",
        Pen = 13 => "Pen",
        Touchpad = 14 => "Touchpad",
        Modem = 15 => "Modem",
        Network = 16 => "Network",
        Headset = 17 => "Headset",
        Speakers = 18 => "Speakers",
        Headphones = 19 => "Headphones",
        Video = 20 => "Video",
        OtherAudio = 21 => "Other Audio",
        RemoteControl = 22 => "Remote Control",
        Printer = 23 => "Printer",
        Scanner = 24 => "Scanner",
        Camera = 25 => "Camera",
        Wearable = 26 => "Wearable",
        Toy = 27 => "Toy",
        BluetoothGeneric = 28 => "Bluetooth Generic",
    }
}

observed! {
    pub struct Device / DeviceChange {
        kind / Type: DeviceType = DeviceType::Unknown,
        /// It powers the computer.
        power_supply / PowerSupply: bool = false,
        /// In watt-hours, as is the capacity.
        energy / Energy: f64 = 0.0,
        energy_capacity / EnergyCapacity: f64 = 0.0,
        /// In watts.
        change_rate / ChangeRate: f64 = 0.0,
        /// In seconds, 0 while charging.
        time_to_empty / TimeToEmpty: i64 = 0,
        /// In seconds, 0 while discharging.
        time_to_full / TimeToFull: i64 = 0,
        /// From 0 to 1.
        percentage / Percentage: f64 = 0.0,
        is_present / IsPresent: bool = false,
        state / State: DeviceState = DeviceState::Unknown,
        /// From 0 to 100, 0 if it is not known.
        health_percentage / HealthPercentage: f64 = 0.0,
        health_supported / HealthSupported: bool = false,
        icon_name / IconName: String = String::new(),
        is_laptop_battery / IsLaptopBattery: bool = false,
        native_path / NativePath: String = String::new(),
        model / Model: String = String::new(),
        /// Always true but for the display device, which exists before it is known.
        ready / Ready: bool = false,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum UPowerEvent {
    OnBatteryChanged(bool),
    /// The device that sums up the others changed.
    DisplayDeviceChanged(DeviceChange),
    /// By its object path, as in the events after it.
    DeviceAdded(String, Device),
    DeviceRemoved(String),
    DeviceChanged(String, DeviceChange),
}

/// The service, until dropped.
pub struct UPower {
    _remote: Remote<Service>,
    events: Receiver<UPowerEvent>,
}

impl UPower {
    pub fn start(env: &Env, logger: &Logger, waker: Waker) -> Self {
        let (sender, events) = channel(waker);
        let remote = spawn(
            "dux-upower",
            BusKind::System,
            env,
            logger,
            |bus| Service::new(bus, sender),
            |logger| {
                log!(logger, UPOWER, Warning, "Could not connect to DBus. UPower service will not work.");
            },
        );
        Self { _remote: remote, events }
    }

    pub fn drain(&self) -> impl Iterator<Item = UPowerEvent> {
        self.events.try_iter()
    }
}

const SERVICE_PROPERTIES: &[Prop] = &[required("OnBattery", "b")];

const DEVICE_PROPERTIES: &[Prop] = &[
    required("Type", "u").checked(|value| number(value).and_then(DeviceType::from_number).is_some()),
    required("PowerSupply", "b"),
    required("Energy", "d"),
    required("EnergyFull", "d"),
    required("EnergyRate", "d"),
    required("TimeToEmpty", "x"),
    required("TimeToFull", "x"),
    required("Percentage", "d"),
    required("IsPresent", "b"),
    required("State", "u").checked(|value| number(value).and_then(DeviceState::from_number).is_some()),
    required("Capacity", "d"),
    required("IconName", "s"),
    required("NativePath", "s"),
    required("Model", "s"),
];

fn number(value: &Value) -> Option<i64> {
    value.as_u32().map(i64::from)
}

struct Entry {
    props: Props<Service>,
    /// What the owner knows.
    known: Option<Device>,
}

struct Service {
    events: EventSender<UPowerEvent>,
    props: Option<Props<Service>>,
    on_battery: bool,
    display: Option<Props<Service>>,
    display_known: Device,
    devices: BTreeMap<String, Entry>,
}

impl Service {
    fn new(bus: &mut Bus<Self>, events: EventSender<UPowerEvent>) -> Self {
        let service = Target::new(SERVICE, PATH, SERVICE);
        bus.subscribe(SignalRule::of(&service, "DeviceAdded"), |state, bus, message| {
            if let Ok(path) = message.decode_body::<ObjectPath>() {
                state.add_device(bus, path.as_str());
            }
        });
        bus.subscribe(SignalRule::of(&service, "DeviceRemoved"), |state, bus, message| {
            if let Ok(path) = message.decode_body::<ObjectPath>() {
                state.remove_device(bus, path.as_str());
            }
        });
        bus.follow_service(
            SERVICE,
            |_, bus| log!(bus.logger, UPOWER, Warning, "Could not start UPower. The UPower service will not work."),
            |state, bus, running| if running { state.connect(bus) } else { state.disconnect(bus) },
        );
        Self {
            events,
            props: None,
            on_battery: false,
            display: None,
            display_known: Device::default(),
            devices: BTreeMap::new(),
        }
    }

    fn connect(&mut self, bus: &mut Bus<Self>) {
        let service = Target::new(SERVICE, PATH, SERVICE);
        self.props = Some(Props::follow(bus, service.clone(), SERVICE_PROPERTIES, |s| s.props.as_mut(), |_, _, _| {}));
        bus.call_for(&service, "GetDisplayDevice", &(), |state, bus, path| match path {
            Ok(path) => state.set_display_device(bus, ObjectPath::as_str(&path)),
            Err(error) => log!(bus.logger, UPOWER, Warning, "Failed to get default device: {}", error_text(&error)),
        });
        bus.call_for(&service, "EnumerateDevices", &(), |state, bus, paths: Result<Vec<ObjectPath>, _>| match paths {
            Ok(paths) => paths.iter().for_each(|path| state.add_device(bus, path.as_str())),
            Err(error) => log!(bus.logger, UPOWER, Warning, "Failed to enumerate devices: {}", error_text(&error)),
        });
    }

    fn disconnect(&mut self, bus: &mut Bus<Self>) {
        for props in [self.props.take(), self.display.take()].into_iter().flatten() {
            props.close(bus);
        }
        for path in self.devices.keys().cloned().collect::<Vec<_>>() {
            self.remove_device(bus, &path);
        }
    }

    fn set_display_device(&mut self, bus: &mut Bus<Self>, path: &str) {
        let target = Target::new(SERVICE, path, DEVICE);
        let props = Props::follow(bus, target, DEVICE_PROPERTIES, |s| s.display.as_mut(), |_, _, _| {});
        if let Some(old) = self.display.replace(props) {
            old.close(bus);
        }
    }

    fn add_device(&mut self, bus: &mut Bus<Self>, path: &str) {
        if self.devices.contains_key(path) {
            log!(bus.logger, UPOWER, Debug, "Skipping duplicate registration of UPowerDevice {}", quote(path));
            return;
        }
        let target = Target::new(SERVICE, path, DEVICE);
        let key = path.to_owned();
        let props = Props::follow(
            bus,
            target,
            DEVICE_PROPERTIES,
            move |s| s.devices.get_mut(&key).map(|entry| &mut entry.props),
            |_, _, _| {},
        );
        self.devices.insert(path.to_owned(), Entry { props, known: None });
    }

    fn remove_device(&mut self, bus: &mut Bus<Self>, path: &str) {
        let Some(entry) = self.devices.remove(path) else {
            let path = quote(path);
            log!(bus.logger, UPOWER, Warning, "UPower service sent removal signal for {path} which is not registered.");
            return;
        };
        entry.props.close(bus);
        if entry.known.is_some() {
            self.events.send(UPowerEvent::DeviceRemoved(path.to_owned()));
        }
    }
}

fn read(props: &Props<Service>) -> Device {
    let seconds = |name| props.get(name).and_then(Value::as_i64).unwrap_or_default();
    let kind = props.get("Type").and_then(number).and_then(DeviceType::from_number).unwrap_or(DeviceType::Unknown);
    let state = props.get("State").and_then(number).and_then(DeviceState::from_number).unwrap_or(DeviceState::Unknown);
    let power_supply = props.bool("PowerSupply");
    let health = props.f64("Capacity");
    Device {
        kind,
        power_supply,
        energy: props.f64("Energy"),
        energy_capacity: props.f64("EnergyFull"),
        change_rate: props.f64("EnergyRate"),
        time_to_empty: seconds("TimeToEmpty"),
        time_to_full: seconds("TimeToFull"),
        percentage: props.f64("Percentage") * 0.01,
        is_present: props.bool("IsPresent"),
        state,
        health_percentage: health,
        health_supported: health != 0.0,
        icon_name: props.str("IconName"),
        is_laptop_battery: kind == DeviceType::Battery && power_supply,
        native_path: props.str("NativePath"),
        model: props.str("Model"),
        ready: props.is_ready(),
    }
}

impl State for Service {
    fn settle(&mut self, _: &mut Bus<Self>) {
        let on_battery = self.props.as_ref().is_some_and(|props| props.bool("OnBattery"));
        if on_battery != self.on_battery {
            self.on_battery = on_battery;
            self.events.send(UPowerEvent::OnBatteryChanged(on_battery));
        }
        let display = self.display.as_ref().map(read).unwrap_or_default();
        for change in self.display_known.changes_to(&display) {
            self.events.send(UPowerEvent::DisplayDeviceChanged(change));
        }
        self.display_known = display;

        for (path, entry) in &mut self.devices {
            if !entry.props.is_ready() {
                continue;
            }
            let device = read(&entry.props);
            match &entry.known {
                None => _ = self.events.send(UPowerEvent::DeviceAdded(path.clone(), device.clone())),
                Some(known) => {
                    for change in known.changes_to(&device) {
                        self.events.send(UPowerEvent::DeviceChanged(path.clone(), change));
                    }
                }
            }
            entry.known = Some(device);
        }
    }
}
