// Ported from src/services/upower of dux-qt-runtime (LGPL-3.0-only).
use super::*;

pub(super) fn register(e: &Engine) {
    e.register(
        "Quickshell.Services.UPower",
        &[],
        &[
            ("UPower", &UPOWER),
            ("UPowerDeviceState", &UPOWER_DEVICE_STATE),
            ("UPowerDeviceType", &UPOWER_DEVICE_TYPE),
            ("UPowerDevice", &UPOWER_DEVICE),
            ("PowerProfile", &POWER_PROFILE),
            ("PerformanceDegradationReason", &PERFORMANCE_DEGRADATION_REASON),
            ("powerProfileHold", &POWER_PROFILE_HOLD),
            ("PowerProfiles", &POWER_PROFILES),
        ],
    );
}

class! {
    UPOWER "UPower", mod manager {
        qt: "qs::service::upower::UPowerQml";
        kind: Kind::Singleton;
        state: |_| Rc::new(Root);
        props {
            DISPLAY_DEVICE "displayDevice": Ty::Object("UPowerDevice"), flag::READONLY;
            DEVICES "devices": Ty::Object("ObjectModel"), flag::READONLY;
            ON_BATTERY "onBattery": Ty::Bool, flag::READONLY;
        }
    }
}

class! {
    UPOWER_DEVICE_STATE "UPowerDeviceState", mod upower_device_state {
        qt: "qs::service::upower::UPowerDeviceState";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Unknown",
                1 => "Charging",
                2 => "Discharging",
                3 => "Empty",
                4 => "Fully Charged",
                5 => "Pending Charge",
                6 => "Pending Discharge",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Unknown = 0,
                Charging = 1,
                Discharging = 2,
                Empty = 3,
                FullyCharged = 4,
                PendingCharge = 5,
                PendingDischarge = 6,
            }
        }
    }
}

class! {
    UPOWER_DEVICE_TYPE "UPowerDeviceType", mod upower_device_type {
        qt: "qs::service::upower::UPowerDeviceType";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Unknown",
                1 => "Line Power",
                2 => "Battery",
                3 => "Ups",
                4 => "Monitor",
                5 => "Mouse",
                6 => "Keyboard",
                7 => "Pda",
                8 => "Phone",
                9 => "Media Player",
                10 => "Tablet",
                11 => "Computer",
                12 => "Gaming Input",
                13 => "Pen",
                14 => "Touchpad",
                15 => "Modem",
                16 => "Network",
                17 => "Headset",
                18 => "Speakers",
                19 => "Headphones",
                20 => "Video",
                21 => "Other Audio",
                22 => "Remote Control",
                23 => "Printer",
                24 => "Scanner",
                25 => "Camera",
                26 => "Wearable",
                27 => "Toy",
                28 => "Bluetooth Generic",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Unknown = 0,
                LinePower = 1,
                Battery = 2,
                Ups = 3,
                Monitor = 4,
                Mouse = 5,
                Keyboard = 6,
                Pda = 7,
                Phone = 8,
                MediaPlayer = 9,
                Tablet = 10,
                Computer = 11,
                GamingInput = 12,
                Pen = 13,
                Touchpad = 14,
                Modem = 15,
                Network = 16,
                Headset = 17,
                Speakers = 18,
                Headphones = 19,
                Video = 20,
                OtherAudio = 21,
                RemoteControl = 22,
                Printer = 23,
                Scanner = 24,
                Camera = 25,
                Wearable = 26,
                Toy = 27,
                BluetoothGeneric = 28,
            }
        }
    }
}

class! {
    UPOWER_DEVICE "UPowerDevice", mod upower_device {
        qt: "qs::service::upower::UPowerDevice";
        kind: Kind::Abstract("UPowerDevices can only be acquired from UPower");
        props {
            TYPE "type": Ty::Enum("Enum"), flag::READONLY;
            POWER_SUPPLY "powerSupply": Ty::Bool, flag::READONLY;
            ENERGY "energy": Ty::Real, flag::READONLY;
            ENERGY_CAPACITY "energyCapacity": Ty::Real, flag::READONLY;
            CHANGE_RATE "changeRate": Ty::Real, flag::READONLY;
            TIME_TO_EMPTY "timeToEmpty": Ty::Real, flag::READONLY;
            TIME_TO_FULL "timeToFull": Ty::Real, flag::READONLY;
            PERCENTAGE "percentage": Ty::Real, flag::READONLY;
            IS_PRESENT "isPresent": Ty::Bool, flag::READONLY;
            STATE "state": Ty::Enum("Enum"), flag::READONLY;
            HEALTH_PERCENTAGE "healthPercentage": Ty::Real, flag::READONLY;
            HEALTH_SUPPORTED "healthSupported": Ty::Bool, flag::READONLY;
            ICON_NAME "iconName": Ty::String, flag::READONLY;
            IS_LAPTOP_BATTERY "isLaptopBattery": Ty::Bool, flag::READONLY;
            NATIVE_PATH "nativePath": Ty::String, flag::READONLY;
            MODEL "model": Ty::String, flag::READONLY;
            READY "ready": Ty::Bool, flag::READONLY;
        }
    }
}

class! {
    POWER_PROFILE "PowerProfile", mod power_profile {
        qt: "qs::service::upower::PowerProfile";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "PowerSaver",
                1 => "Balanced",
                2 => "Performance",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                PowerSaver = 0,
                Balanced = 1,
                Performance = 2,
            }
        }
    }
}

class! {
    PERFORMANCE_DEGRADATION_REASON "PerformanceDegradationReason", mod performance_degradation_reason {
        qt: "qs::service::upower::PerformanceDegradationReason";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                1 => "LapDetected",
                2 => "HighTemperature",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                None = 0,
                LapDetected = 1,
                HighTemperature = 2,
            }
        }
    }
}

class! {
    POWER_PROFILE_HOLD "powerProfileHold", mod power_profile_hold {
        kind: Kind::Abstract("provided by the service");
        props {
            PROFILE "profile": Ty::Enum("Enum"), flag::READONLY;
            APPLICATION_ID "applicationId": Ty::String, flag::READONLY;
            REASON "reason": Ty::String, flag::READONLY;
        }
    }
}

class! {
    POWER_PROFILES "PowerProfiles", mod power_profiles {
        qt: "qs::service::upower::PowerProfilesQml";
        kind: Kind::Singleton;
        state: |_| Rc::new(Profiles);
        props {
            PROFILE "profile": Ty::Enum("Enum") => Def::Num(1.);
            HAS_PERFORMANCE_PROFILE "hasPerformanceProfile": Ty::Bool, flag::READONLY;
            DEGRADATION_REASON "degradationReason": Ty::Enum("Enum"), flag::READONLY;
            HOLDS "holds": Ty::Array, flag::READONLY;
        }
    }
}
struct Root;
impl Native for Root {
    fn begin(&self, o: &Obj) {
        model(o, manager::DEVICES);
        o.set(manager::DISPLAY_DEVICE, child(o, &UPOWER_DEVICE));
        #[cfg(target_os = "linux")]
        linux::start(o);
    }
}
struct Profiles;
impl Native for Profiles {
    #[cfg(target_os = "linux")]
    fn begin(&self, o: &Obj) {
        use dux_services::power_profiles::PowerProfiles;
        let (env, log) = environment(o);
        listen!(o, PowerProfiles, Rc::new(PowerProfiles::start(&env, &log, o.engine().waker())), linux::profiles);
    }
    #[cfg(target_os = "linux")]
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        use dux_services::power_profiles::{PowerProfile, PowerProfiles};
        if slot == power_profiles::PROFILE {
            o.engine().provided::<PowerProfiles>()?.set_profile(PowerProfile::from_number(v.number() as i64)?);
            return None;
        }
        Some(v)
    }
}
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use dux_services::{power_profiles::PowerProfilesEvent, upower as api};
    pub(super) fn start(o: &Obj) {
        let (env, log) = environment(o);
        listen!(o, api::UPower, Rc::new(api::UPower::start(&env, &log, o.engine().waker())), event);
    }
    #[derive(Default)]
    struct Devices(Objects<String>);
    fn event(o: &Obj, event: api::UPowerEvent) {
        use api::UPowerEvent::*;
        use manager::*;
        let devices = o.engine().provided_or(Devices::default);
        match event {
            OnBatteryChanged(v) => o.set(ON_BATTERY, v),
            DisplayDeviceChanged(c) => change_upower_device(&o.get(DISPLAY_DEVICE).as_object().unwrap(), c),
            DeviceAdded(path, data) => {
                let d = child(o, &UPOWER_DEVICE);
                devices.0.insert(path, &d);
                fill_upower_device(&d, data);
                append(o, DEVICES, &d);
            }
            DeviceRemoved(path) => {
                if let Some(d) = devices.0.take(&path) {
                    remove(o, DEVICES, &d);
                    d.destroy()
                }
            }
            DeviceChanged(path, c) => {
                if let Some(d) = devices.0.get(&path) {
                    change_upower_device(&d, c)
                }
            }
        }
    }
    pub(super) fn profiles(o: &Obj, event: PowerProfilesEvent) {
        use PowerProfilesEvent::*;
        use power_profiles::*;
        match event {
            ProfileChanged(p) => publish(o, PROFILE, p as i32),
            HasPerformanceProfileChanged(v) => publish(o, HAS_PERFORMANCE_PROFILE, v),
            DegradationReasonChanged(r) => publish(o, DEGRADATION_REASON, r as i32),
            HoldsChanged(holds) => {
                let list = holds
                    .into_iter()
                    .map(|h| {
                        o.engine().js().object(&[
                            ("profile", (h.profile as i32).into()),
                            ("applicationId", h.application_id.into()),
                            ("reason", h.reason.into()),
                        ])
                    })
                    .collect::<Vec<_>>();
                publish(o, HOLDS, list)
            }
        }
    }
    projection! { fill_upower_device, change_upower_device, Device, DeviceChange, |o, v| {
        kind / Type => publish(o, upower_device::TYPE, v as i32);
        power_supply / PowerSupply => publish(o, upower_device::POWER_SUPPLY, v);
        energy / Energy => publish(o, upower_device::ENERGY, v);
        energy_capacity / EnergyCapacity => publish(o, upower_device::ENERGY_CAPACITY, v);
        change_rate / ChangeRate => publish(o, upower_device::CHANGE_RATE, v);
        time_to_empty / TimeToEmpty => publish(o, upower_device::TIME_TO_EMPTY, v as f64);
        time_to_full / TimeToFull => publish(o, upower_device::TIME_TO_FULL, v as f64);
        percentage / Percentage => publish(o, upower_device::PERCENTAGE, v);
        is_present / IsPresent => publish(o, upower_device::IS_PRESENT, v);
        state / State => publish(o, upower_device::STATE, v as i32);
        health_percentage / HealthPercentage => publish(o, upower_device::HEALTH_PERCENTAGE, v);
        health_supported / HealthSupported => publish(o, upower_device::HEALTH_SUPPORTED, v);
        icon_name / IconName => publish(o, upower_device::ICON_NAME, v);
        is_laptop_battery / IsLaptopBattery => publish(o, upower_device::IS_LAPTOP_BATTERY, v);
        native_path / NativePath => publish(o, upower_device::NATIVE_PATH, v);
        model / Model => publish(o, upower_device::MODEL, v);
        ready / Ready => publish(o, upower_device::READY, v);
    }}
}
