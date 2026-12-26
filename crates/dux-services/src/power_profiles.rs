//! The power profile of the computer, from power-profiles-daemon.
//!
//! Ported from src/services/upower/powerprofiles.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::sync::mpsc::Receiver;

use crate::dbus::{Bus, BusKind, Prop, Props, Remote, State, Target, Value, required, spawn};
use crate::env::Env;
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::service::{EventSender, Waker, channel, named_enum, observed};

const POWER_PROFILES: Category = Category::new("quickshell.service.powerprofiles", Level::Warning);

const SERVICE: &str = "org.freedesktop.UPower.PowerProfiles";
const PATH: &str = "/org/freedesktop/UPower/PowerProfiles";

named_enum! {
    pub enum PowerProfile: u8 {
        PowerSaver = 0 => "PowerSaver",
        Balanced = 1 => "Balanced",
        Performance = 2 => "Performance",
    }
}

named_enum! {
    /// Why the computer is slower than it could be. The C++ runtime calls the first one "Invalid".
    pub enum DegradationReason: u8 {
        None = 0 => "Invalid",
        LapDetected = 1 => "LapDetected",
        HighTemperature = 2 => "HighTemperature",
    }
}

impl PowerProfile {
    fn from_wire(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|profile| profile.to_wire() == name)
    }

    fn to_wire(self) -> &'static str {
        match self {
            Self::PowerSaver => "power-saver",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
        }
    }
}

impl DegradationReason {
    fn from_wire(name: &str) -> Option<Self> {
        match name {
            "" => Some(Self::None),
            "lap-detected" => Some(Self::LapDetected),
            "high-operating-temperature" => Some(Self::HighTemperature),
            _ => None,
        }
    }
}

/// A profile that an application holds for as long as it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileHold {
    pub profile: PowerProfile,
    pub application_id: String,
    pub reason: String,
}

observed! {
    pub struct PowerProfilesState / PowerProfilesEvent {
        profile / ProfileChanged: PowerProfile = PowerProfile::Balanced,
        has_performance_profile / HasPerformanceProfileChanged: bool = false,
        degradation_reason / DegradationReasonChanged: DegradationReason = DegradationReason::None,
        holds / HoldsChanged: Vec<ProfileHold> = Vec::new(),
    }
}

/// The service, until dropped.
pub struct PowerProfiles {
    remote: Remote<Service>,
    events: Receiver<PowerProfilesEvent>,
}

impl PowerProfiles {
    pub fn start(env: &Env, logger: &Logger, waker: Waker) -> Self {
        let (sender, events) = channel(waker);
        let remote = spawn(
            "dux-power-profiles",
            BusKind::System,
            env,
            logger,
            |bus| Service::new(bus, sender),
            |logger| {
                log!(
                    logger,
                    POWER_PROFILES,
                    Warning,
                    "Could not connect to DBus. PowerProfiles services will not work."
                );
            },
        );
        Self { remote, events }
    }

    pub fn drain(&self) -> impl Iterator<Item = PowerProfilesEvent> {
        self.events.try_iter()
    }

    pub fn set_profile(&self, profile: PowerProfile) {
        self.remote.run(move |state, bus| state.set_profile(bus, profile));
    }
}

const PROPERTIES: &[Prop] = &[
    required("ActiveProfile", "s").checked(|value| value.as_str().and_then(PowerProfile::from_wire).is_some()),
    required("Profiles", "aa{sv}").checked(|value| holds(value).is_some()),
    required("PerformanceDegraded", "s")
        .checked(|value| value.as_str().and_then(DegradationReason::from_wire).is_some()),
    required("ActiveProfileHolds", "aa{sv}").checked(|value| holds(value).is_some()),
];

/// The profiles in a list, with who holds them if it says. None if one is unknown.
fn holds(value: &Value) -> Option<Vec<ProfileHold>> {
    let (_, entries) = value.as_array()?;
    entries
        .iter()
        .map(|entry| {
            let (_, _, entry) = entry.as_dict()?;
            let text = |key: &str| {
                entry.iter().find(|(k, _)| k.as_str() == Some(key)).and_then(|(_, v)| v.as_str()).unwrap_or_default()
            };
            Some(ProfileHold {
                profile: PowerProfile::from_wire(text("Profile"))?,
                application_id: text("ApplicationId").to_owned(),
                reason: text("Reason").to_owned(),
            })
        })
        .collect()
}

struct Service {
    events: EventSender<PowerProfilesEvent>,
    props: Option<Props<Service>>,
    known: PowerProfilesState,
}

impl Service {
    fn new(bus: &mut Bus<Self>, events: EventSender<PowerProfilesEvent>) -> Self {
        bus.follow_service(
            SERVICE,
            |_, bus| {
                log!(
                    bus.logger,
                    POWER_PROFILES,
                    Warning,
                    "Could not start PowerProfilesDaemon. The PowerProfiles service will not work."
                );
            },
            |state, bus, running| {
                if running {
                    let target = Target::new(SERVICE, PATH, SERVICE);
                    state.props = Some(Props::follow(bus, target, PROPERTIES, |s| s.props.as_mut(), |_, _, _| {}));
                } else if let Some(props) = state.props.take() {
                    props.close(bus);
                }
            },
        );
        Self { events, props: None, known: PowerProfilesState::default() }
    }

    fn set_profile(&mut self, bus: &mut Bus<Self>, profile: PowerProfile) {
        let Some(props) = &mut self.props else {
            log!(
                bus.logger,
                POWER_PROFILES,
                Critical,
                "Cannot set power profile: power-profiles-daemon not accessible or not running"
            );
            return;
        };
        if profile == PowerProfile::Performance && !self.known.has_performance_profile {
            log!(
                bus.logger,
                POWER_PROFILES,
                Critical,
                "Cannot request performance profile as it is not present for this device."
            );
            return;
        }
        // Shown as set right away.
        props.put("ActiveProfile", profile.to_wire().into());
        props.write(bus, "ActiveProfile", profile.to_wire().into());
    }
}

impl State for Service {
    fn settle(&mut self, _: &mut Bus<Self>) {
        let state = self.props.as_ref().map(read).unwrap_or_default();
        for change in self.known.changes_to(&state) {
            self.events.send(change);
        }
        self.known = state;
    }
}

fn read(props: &Props<Service>) -> PowerProfilesState {
    let list = |name| props.get(name).and_then(holds).unwrap_or_default();
    let text = |name| props.get(name).and_then(Value::as_str);
    PowerProfilesState {
        profile: text("ActiveProfile").and_then(PowerProfile::from_wire).unwrap_or(PowerProfile::Balanced),
        has_performance_profile: list("Profiles").iter().any(|p| p.profile == PowerProfile::Performance),
        degradation_reason: text("PerformanceDegraded")
            .and_then(DegradationReason::from_wire)
            .unwrap_or(DegradationReason::None),
        holds: list("ActiveProfileHolds"),
    }
}
