//! The D-Bus services against services made up here, on a bus of their own. What they should make of them was written
//! down by the C++ runtime, which can do so again:
//!
//! ```sh
//! DUX_QS=/path/to/dux-qt-runtime DUX_BLESS=1 cargo test -p dux-services --test dbus_services -- --ignored
//! ```
#![cfg(target_os = "linux")]

use std::collections::{BTreeMap, HashMap};

use dux_services::bluetooth::{Adapter, Bluetooth, BluetoothEvent};
use dux_services::mpris::{LoopState, Mpris, MprisEvent, PlaybackState, Player};
use dux_services::network::{DeviceType, NetworkEvent, NetworkId, Networking, Networks, NmSettings};
use dux_services::notifications::{Notification, NotificationEvent, NotificationImage, NotificationServer, Support};
use dux_services::polkit::{AuthFlow, AuthRequest, HelperPaths, Identity, PolkitAgent, PolkitEvent};
use dux_services::power_profiles::{PowerProfile, PowerProfiles, PowerProfilesState};
use dux_services::service::noop_waker;
use dux_services::tray::{MenuEntry, MenuIcon, Tray, TrayEvent, TrayIcon, TrayItem};
use dux_services::upower::{Device, UPower, UPowerEvent};
use dux_services::variant::Variant;
use rune_dbus::{Connection, DecodeBody, EncodeBody, MatchRule, ObjectPath, Signature, SubscriptionId, Value};

mod common;
use common::dbus::{CppShell, Mock, Shell, TIMEOUT, TestBus, Transcript, assert_golden, settled, until};
use common::logger;

/// Runs a scenario with this crate, and with the C++ runtime when asked.
macro_rules! scenario {
    ($name:ident, $cpp_name:ident, $rust:expr, $cpp:expr, $scenario:expr) => {
        #[test]
        fn $name() {
            let Some(bus) = TestBus::new() else { return };
            assert_golden(stringify!($name), &$scenario(&bus, &|bus: &TestBus| Box::new($rust(bus)) as Box<dyn Shell>));
        }

        #[test]
        #[ignore = "needs the C++ runtime"]
        fn $cpp_name() {
            let bus = TestBus::new().unwrap();
            assert_golden(stringify!($name), &$scenario(&bus, &|bus: &TestBus| Box::new($cpp(bus)) as Box<dyn Shell>));
        }
    };
}

type Start<'a> = &'a dyn Fn(&TestBus) -> Box<dyn Shell>;

/// Numbers as JavaScript shows them.
fn number(value: f64) -> String {
    value.to_string()
}

const UPOWER: &str = "org.freedesktop.UPower";
const UPOWER_PATH: &str = "/org/freedesktop/UPower";
const UPOWER_DEVICE: &str = "org.freedesktop.UPower.Device";

struct UPowerShell {
    upower: UPower,
    on_battery: bool,
    display: Device,
    devices: BTreeMap<String, Device>,
}

impl UPowerShell {
    fn start(bus: &TestBus) -> Self {
        Self {
            upower: UPower::start(&bus.env, &logger().0, noop_waker()),
            on_battery: false,
            display: Device::default(),
            devices: BTreeMap::new(),
        }
    }
}

const UPOWER_QML: &str = r#"
    function show(d) {
        return [UPowerDeviceType.toString(d.type), d.powerSupply, d.energy, d.energyCapacity, d.changeRate,
            d.timeToEmpty, d.timeToFull, d.percentage.toFixed(4), d.isPresent, UPowerDeviceState.toString(d.state),
            d.healthPercentage, d.healthSupported, d.iconName, d.isLaptopBattery, d.nativePath, d.model, d.ready]
            .join("|");
    }
    function dump() {
        const devices = UPower.devices.values.map(show);
        devices.sort();
        return [UPower.onBattery, show(UPower.displayDevice), ...devices].join("\n");
    }
"#;

fn show_device(d: &Device) -> String {
    [
        d.kind.to_string(),
        d.power_supply.to_string(),
        number(d.energy),
        number(d.energy_capacity),
        number(d.change_rate),
        d.time_to_empty.to_string(),
        d.time_to_full.to_string(),
        format!("{:.4}", d.percentage),
        d.is_present.to_string(),
        d.state.to_string(),
        number(d.health_percentage),
        d.health_supported.to_string(),
        d.icon_name.clone(),
        d.is_laptop_battery.to_string(),
        d.native_path.clone(),
        d.model.clone(),
        d.ready.to_string(),
    ]
    .join("|")
}

impl Shell for UPowerShell {
    fn dump(&mut self) -> String {
        for event in self.upower.drain() {
            match event {
                UPowerEvent::OnBatteryChanged(value) => self.on_battery = value,
                UPowerEvent::DisplayDeviceChanged(change) => self.display.apply(change),
                UPowerEvent::DeviceAdded(path, device) => assert!(self.devices.insert(path, device).is_none()),
                UPowerEvent::DeviceRemoved(path) => _ = self.devices.remove(&path).unwrap(),
                UPowerEvent::DeviceChanged(path, change) => self.devices.get_mut(&path).unwrap().apply(change),
            }
        }
        let mut devices: Vec<_> = self.devices.values().map(show_device).collect();
        devices.sort();
        [vec![self.on_battery.to_string(), show_device(&self.display)], devices].concat().join("\n")
    }

    fn run(&mut self, _: &str) {}
}

fn device(kind: u32, model: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("Type", kind.into()),
        ("PowerSupply", true.into()),
        ("Energy", 30.5.into()),
        ("EnergyFull", 61.0.into()),
        ("EnergyRate", 7.25.into()),
        ("TimeToEmpty", 15120i64.into()),
        ("TimeToFull", 0i64.into()),
        ("Percentage", 50.0.into()),
        ("IsPresent", true.into()),
        ("State", 2u32.into()),
        ("Capacity", 93.5.into()),
        ("IconName", "battery-good-symbolic".into()),
        ("NativePath", "BAT0".into()),
        ("Model", model.into()),
        ("Serial", "not asked for".into()),
    ]
}

fn paths(paths: &[&str]) -> Vec<ObjectPath> {
    paths.iter().map(|path| ObjectPath::new(*path).unwrap()).collect()
}

fn upower_scenario(bus: &TestBus, start: Start) -> String {
    let mock = Mock::new(bus, UPOWER);
    mock.object(UPOWER_PATH, UPOWER, &[("OnBattery", true.into())]);
    mock.object("/d/display", UPOWER_DEVICE, &device(2, ""));
    mock.object("/d/battery", UPOWER_DEVICE, &device(2, "battery"));
    mock.object("/d/line", UPOWER_DEVICE, &device(1, "line"));
    let mut broken = device(5, "mouse");
    broken.retain(|(name, _)| *name != "Energy" && *name != "IconName");
    broken.push(("State", 9u32.into()));
    broken.push(("Percentage", "many".into()));
    mock.object("/d/mouse", UPOWER_DEVICE, &broken);
    mock.method(UPOWER, "GetDisplayDevice", |_, _| Ok((ObjectPath::from_static("/d/display"),)));
    mock.method(UPOWER, "EnumerateDevices", |_, _| Ok((paths(&["/d/battery", "/d/line", "/d/gone"]),)));
    let mock = mock.start();

    let mut shell = start(bus);
    let mut t = Transcript { shell: &mut *shell, text: String::new() };
    t.step("start", &[], || {});
    t.step("changes", &[], || {
        mock.set("/d/battery", UPOWER_DEVICE, &[("State", 1u32.into()), ("Percentage", 51.5.into())]);
        mock.set("/d/display", UPOWER_DEVICE, &[("PowerSupply", false.into())]);
        mock.set(UPOWER_PATH, UPOWER, &[("OnBattery", false.into())]);
    });
    t.step("invalidated", &[], || {
        mock.put("/d/battery", UPOWER_DEVICE, "Energy", 31.0.into());
        mock.invalidate("/d/battery", UPOWER_DEVICE, "Energy");
    });
    t.step("invalid values are not taken", &[], || {
        mock.set(
            "/d/battery",
            UPOWER_DEVICE,
            &[("State", 77u32.into()), ("Type", 1.5.into()), ("Capacity", 0.0.into())],
        );
    });
    t.step("added", &[], || {
        mock.emit(UPOWER_PATH, UPOWER, "DeviceAdded", &(ObjectPath::from_static("/d/mouse"),));
        mock.emit(UPOWER_PATH, UPOWER, "DeviceAdded", &(ObjectPath::from_static("/d/mouse"),));
    });
    t.step("removed", &[], || {
        mock.emit(UPOWER_PATH, UPOWER, "DeviceRemoved", &(ObjectPath::from_static("/d/battery"),));
        mock.emit(UPOWER_PATH, UPOWER, "DeviceRemoved", &(ObjectPath::from_static("/d/never"),));
    });
    t.text
}

scenario!(
    upower,
    upower_cpp,
    UPowerShell::start,
    |bus| CppShell::start(bus, "import Quickshell.Services.UPower", UPOWER_QML),
    upower_scenario
);

const PROFILES: &str = "org.freedesktop.UPower.PowerProfiles";
const PROFILES_PATH: &str = "/org/freedesktop/UPower/PowerProfiles";

struct ProfilesShell(PowerProfiles, PowerProfilesState);

const PROFILES_QML: &str = r#"
    function dump() {
        const holds = PowerProfiles.holds.map(h => [PowerProfile.toString(h.profile), h.applicationId, h.reason]);
        return [PowerProfile.toString(PowerProfiles.profile), PowerProfiles.hasPerformanceProfile,
            PerformanceDegradationReason.toString(PowerProfiles.degradationReason), ...holds].join("|");
    }
"#;

impl Shell for ProfilesShell {
    fn dump(&mut self) -> String {
        self.0.drain().for_each(|change| self.1.apply(change));
        let state = &self.1;
        let mut parts = vec![
            state.profile.to_string(),
            state.has_performance_profile.to_string(),
            state.degradation_reason.to_string(),
        ];
        parts.extend(state.holds.iter().map(|h| format!("{},{},{}", h.profile, h.application_id, h.reason)));
        parts.join("|")
    }

    fn run(&mut self, command: &str) {
        let name = command.rsplit('.').next().unwrap();
        self.0.set_profile(*PowerProfile::ALL.iter().find(|profile| profile.name() == name).unwrap());
    }
}

fn dicts(dicts: &[&[(&str, &str)]]) -> Value {
    let dict = |entries: &[(&str, &str)]| {
        let entries = entries.iter().map(|(k, v)| (Value::from(*k), Value::from(*v))).collect();
        Value::Dict(Signature::from_static("s"), Signature::from_static("v"), entries)
    };
    Value::Array(Signature::from_static("a{sv}"), dicts.iter().map(|entries| dict(entries)).collect())
}

fn profiles_scenario(bus: &TestBus, start: Start) -> String {
    let mock = Mock::new(bus, PROFILES);
    let properties = [
        ("ActiveProfile", "power-saver".into()),
        ("PerformanceDegraded", "".into()),
        ("Profiles", dicts(&[&[("Profile", "power-saver"), ("Driver", "x")], &[("Profile", "balanced")]])),
        ("ActiveProfileHolds", dicts(&[])),
    ];
    mock.object(PROFILES_PATH, PROFILES, &properties);
    let mock = mock.start();

    let mut shell = start(bus);
    until(&mut *shell, |dump| dump.starts_with("PowerSaver"));
    let mut t = Transcript { shell: &mut *shell, text: String::new() };
    t.step("start", &[&mock], || {});
    t.run("PowerProfiles.profile = PowerProfile.Performance", &[&mock]);
    t.run("PowerProfiles.profile = PowerProfile.Balanced", &[&mock]);
    t.step("changes", &[], || {
        let holds = dicts(&[&[("Profile", "performance"), ("ApplicationId", "game"), ("Reason", "fun")]]);
        let profiles = dicts(&[&[("Profile", "performance")]]);
        let changes = [("ActiveProfileHolds", holds), ("PerformanceDegraded", "lap-detected".into())];
        mock.set(PROFILES_PATH, PROFILES, &changes);
        mock.set(PROFILES_PATH, PROFILES, &[("Profiles", profiles)]);
    });
    t.run("PowerProfiles.profile = PowerProfile.Performance", &[&mock]);
    t.step("invalid values are not taken", &[], || {
        let changes = [
            ("ActiveProfile", "turbo".into()),
            ("PerformanceDegraded", "bored".into()),
            ("Profiles", dicts(&[&[("Profile", "turbo")]])),
            ("ActiveProfileHolds", dicts(&[&[("Reason", "none")]])),
        ];
        mock.set(PROFILES_PATH, PROFILES, &changes);
    });
    t.text
}

scenario!(
    power_profiles,
    power_profiles_cpp,
    |bus: &TestBus| ProfilesShell(
        PowerProfiles::start(&bus.env, &logger().0, noop_waker()),
        PowerProfilesState::default()
    ),
    |bus| CppShell::start(bus, "import Quickshell.Services.UPower", PROFILES_QML),
    profiles_scenario
);

const APP: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";

struct MprisShell {
    mpris: Mpris,
    players: BTreeMap<String, Player>,
    changes: Vec<String>,
}

impl MprisShell {
    fn start(bus: &TestBus) -> Self {
        Self { mpris: Mpris::start(&bus.env, &logger().0, noop_waker()), players: BTreeMap::new(), changes: Vec::new() }
    }
}

const MPRIS_QML: &str = r#"
    property var changes: []
    property var player: Mpris.players.values[0]
    Instantiator {
        model: Mpris.players
        Connections {
            required property MprisPlayer modelData
            target: modelData
            function onTrackChanged() { root.changes.push("track " + modelData.trackTitle); }
            function onPostTrackChanged() { root.changes.push("post " + modelData.trackTitle); }
        }
    }
    function show(p) {
        return [p.identity, p.desktopEntry, p.canControl, p.canPlay, p.canPause, p.canTogglePlaying, p.canSeek,
            p.canGoNext, p.canGoPrevious, p.canQuit, p.canRaise, p.canSetFullscreen, p.fullscreen,
            p.isPlaying ? "moving" : p.position, p.positionSupported,
            p.lengthSupported ? p.length : "none", p.lengthSupported, p.volume, p.volumeSupported, p.uniqueId,
            p.trackTitle, p.trackArtist, p.trackAlbum, p.trackAlbumArtist, p.trackArtUrl,
            MprisPlaybackState.toString(p.playbackState), p.isPlaying, MprisLoopState.toString(p.loopState),
            p.loopSupported, p.rate, p.minRate, p.maxRate, p.shuffle, p.shuffleSupported,
            p.supportedUriSchemes, p.supportedMimeTypes].join("|");
    }
    function dump() {
        const players = Mpris.players.values.map(show);
        players.sort();
        return [...players, changes.join(";")].join("\n");
    }
"#;

fn show_player(p: &Player) -> String {
    let position = p.position.seconds(std::time::Instant::now());
    [
        p.identity.clone(),
        p.desktop_entry.clone(),
        p.can_control.to_string(),
        p.can_play.to_string(),
        p.can_pause.to_string(),
        p.can_toggle_playing.to_string(),
        p.can_seek.to_string(),
        p.can_go_next.to_string(),
        p.can_go_previous.to_string(),
        p.can_quit.to_string(),
        p.can_raise.to_string(),
        p.can_set_fullscreen.to_string(),
        p.fullscreen.to_string(),
        if p.is_playing { "moving".into() } else { number(position) },
        p.position.is_supported().to_string(),
        p.length.map_or("none".into(), number),
        p.length.is_some().to_string(),
        number(p.volume),
        p.volume_supported.to_string(),
        p.unique_id.to_string(),
        p.track_title.clone(),
        p.track_artist.clone(),
        p.track_album.clone(),
        p.track_album_artist.clone(),
        p.track_art_url.clone(),
        p.playback_state.to_string(),
        p.is_playing.to_string(),
        p.loop_state.to_string(),
        p.loop_supported.to_string(),
        number(p.rate),
        number(p.min_rate),
        number(p.max_rate),
        p.shuffle.to_string(),
        p.shuffle_supported.to_string(),
        p.supported_uri_schemes.join(","),
        p.supported_mime_types.join(","),
    ]
    .join("|")
}

impl Shell for MprisShell {
    fn dump(&mut self) -> String {
        for event in self.mpris.drain() {
            match event {
                MprisEvent::PlayerAdded(name, player) => assert!(self.players.insert(name, *player).is_none()),
                MprisEvent::PlayerRemoved(name) => _ = self.players.remove(&name).unwrap(),
                MprisEvent::PlayerChanged(name, change) => self.players.get_mut(&name).unwrap().apply(change),
                MprisEvent::TrackChanged(name) => {
                    self.changes.push(format!("track {}", self.players[&name].track_title))
                }
                MprisEvent::PostTrackChanged(name) => {
                    self.changes.push(format!("post {}", self.players[&name].track_title));
                }
            }
        }
        let mut players: Vec<_> = self.players.values().map(show_player).collect();
        players.sort();
        players.push(self.changes.join(";"));
        players.join("\n")
    }

    fn run(&mut self, command: &str) {
        let (mpris, player) = (&self.mpris, self.players.keys().next().unwrap().as_str());
        match command.strip_prefix("player.").unwrap() {
            "raise()" => mpris.raise(player),
            "quit()" => mpris.quit(player),
            "openUri('file:///a')" => mpris.open_uri(player, "file:///a"),
            "next()" => mpris.next(player),
            "previous()" => mpris.previous(player),
            "seek(-1.23456)" => mpris.seek(player, -1.23456),
            "position = 12.3456" => mpris.set_position(player, 12.3456),
            "position = 20" => mpris.set_position(player, 20.0),
            "volume = 0.3" => mpris.set_volume(player, 0.3),
            "stop()" => mpris.stop(player),
            "pause()" => mpris.pause(player),
            "play()" => mpris.play(player),
            "togglePlaying()" => mpris.toggle_playing(player),
            "loopState = MprisLoopState.Playlist" => mpris.set_loop_state(player, LoopState::Playlist),
            "playbackState = MprisPlaybackState.Paused" => mpris.set_playback_state(player, PlaybackState::Paused),
            "rate = 1.5" => mpris.set_rate(player, 1.5),
            "rate = 9" => mpris.set_rate(player, 9.0),
            "shuffle = true" => mpris.set_shuffle(player, true),
            "fullscreen = true" => mpris.set_fullscreen(player, true),
            command => panic!("{command}"),
        }
    }
}

fn dict(entries: &[(&str, Value)]) -> Value {
    entries.iter().map(|(k, v)| (k.to_string(), v.clone())).collect::<HashMap<_, _>>().into()
}

fn track(title: &str) -> Value {
    dict(&[
        ("mpris:trackid", ObjectPath::new(format!("/track/{title}")).unwrap().into()),
        ("mpris:length", 243_123_456i64.into()),
        ("mpris:artUrl", "file:///cover.png".into()),
        ("xesam:title", title.into()),
        ("xesam:artist", vec!["One".to_owned(), "Two".to_owned()].into()),
        ("xesam:albumArtist", vec!["Three".to_owned()].into()),
        ("xesam:album", "Album".into()),
        ("xesam:url", "file:///track".into()),
    ])
}

fn mpris_scenario(bus: &TestBus, start: Start) -> String {
    let mock = Mock::new(bus, "org.mpris.MediaPlayer2.full");
    let app = [
        ("Identity", "Full".into()),
        ("DesktopEntry", "full".into()),
        ("CanQuit", true.into()),
        ("CanRaise", true.into()),
        ("Fullscreen", false.into()),
        ("CanSetFullscreen", true.into()),
        ("SupportedUriSchemes", vec!["file".to_owned(), "http".to_owned()].into()),
        ("SupportedMimeTypes", vec!["audio/ogg".to_owned()].into()),
    ];
    mock.object(MPRIS_PATH, APP, &app);
    let player = [
        ("CanControl", true.into()),
        ("CanPlay", true.into()),
        ("CanPause", true.into()),
        ("CanSeek", true.into()),
        ("CanGoNext", true.into()),
        ("CanGoPrevious", true.into()),
        ("Position", 5_500_000i64.into()),
        ("Volume", 0.75.into()),
        ("Metadata", track("first")),
        ("PlaybackStatus", "Paused".into()),
        ("LoopStatus", "Track".into()),
        ("Rate", 1.0.into()),
        ("MinimumRate", 0.5.into()),
        ("MaximumRate", 2.0.into()),
        ("Shuffle", false.into()),
    ];
    mock.object(MPRIS_PATH, PLAYER, &player);
    mock.accepts(APP, &["Raise", "Quit"]);
    let methods = ["Next", "Previous", "Pause", "Stop", "Play", "Seek", "SetPosition", "OpenUri"];
    mock.accepts(PLAYER, &methods);
    let mock = mock.start();

    let mut shell = start(bus);
    let mut t = Transcript { shell: &mut *shell, text: String::new() };
    t.step("start", &[&mock], || {});
    for command in [
        "raise()",
        "quit()",
        "openUri('file:///a')",
        "next()",
        "previous()",
        "seek(-1.23456)",
        "position = 12.3456",
        "volume = 0.3",
        "stop()",
        "pause()",
        "togglePlaying()",
        "loopState = MprisLoopState.Playlist",
        "rate = 1.5",
        "rate = 9",
        "shuffle = true",
        "fullscreen = true",
    ] {
        t.run(&format!("player.{command}"), &[&mock]);
    }
    let set = |changes: &[(&str, Value)]| mock.set(MPRIS_PATH, PLAYER, changes);
    t.step("playing", &[&mock], || set(&[("PlaybackStatus", "Playing".into())]));
    t.run("player.togglePlaying()", &[&mock]);
    t.run("player.playbackState = MprisPlaybackState.Paused", &[&mock]);
    t.step("another track", &[&mock], || {
        mock.put(MPRIS_PATH, PLAYER, "Position", 0i64.into());
        set(&[("Metadata", track("second"))]);
    });
    t.step("paused", &[&mock], || {
        mock.put(MPRIS_PATH, PLAYER, "Position", 7_000_000i64.into());
        set(&[("PlaybackStatus", "Paused".into())]);
    });
    t.step("same track, more metadata", &[&mock], || {
        let mut metadata = track("second");
        let Value::Dict(_, _, entries) = &mut metadata else { unreachable!() };
        entries.push(("xesam:genre".into(), vec!["Any".to_owned()].into()));
        set(&[("Metadata", metadata)]);
    });
    t.step("only the title changes", &[&mock], || {
        set(&[("Metadata", dict(&[("xesam:title", "third".into()), ("mpris:length", "long".into())]))]);
    });
    t.run("player.position = 20", &[&mock]);
    t.step("seeked", &[&mock], || mock.emit(MPRIS_PATH, PLAYER, "Seeked", &(33_000_000i64,)));
    t.step("nothing allowed", &[&mock], || {
        set(&[("CanControl", false.into()), ("PlaybackStatus", "Bored".into()), ("LoopStatus", "Never".into())]);
    });
    for command in ["next()", "play()", "stop()", "seek(-1.23456)", "position = 20", "volume = 0.3", "shuffle = true"] {
        t.run(&format!("player.{command}"), &[&mock]);
    }
    t.step("stopped", &[&mock], || set(&[("PlaybackStatus", "Stopped".into())]));

    let bare = Mock::new(bus, "");
    bare.object(MPRIS_PATH, APP, &[("Identity", "Bare".into())]);
    bare.object(MPRIS_PATH, PLAYER, &[("CanControl", true.into()), ("Metadata", dict(&[]))]);
    let bare = bare.start();
    t.step("a player with little", &[], || bare.own("org.mpris.MediaPlayer2.bare"));
    t.step("the first is gone", &[], || mock.disown("org.mpris.MediaPlayer2.full"));
    for command in ["volume = 0.3", "position = 20", "raise()"] {
        t.run(&format!("player.{command}"), &[&bare]);
    }
    t.step("no player", &[], || drop(bare));
    t.text
}

scenario!(
    mpris,
    mpris_cpp,
    MprisShell::start,
    |bus| CppShell::start(bus, "import Quickshell.Services.Mpris", MPRIS_QML),
    mpris_scenario
);

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";

struct NotificationShell {
    server: NotificationServer,
    shown: BTreeMap<u32, (Notification, bool)>,
    closed: Vec<String>,
}

const NOTIFICATIONS_QML: &str = r#"
    property var closed: []
    NotificationServer {
        id: server
        persistenceSupported: true
        bodyMarkupSupported: true
        actionsSupported: true
        imageSupported: true
        inlineReplySupported: true
        extraHints: ["x-one", "x-two"]
        onNotification: n => {
            n.closed.connect(reason => root.closed.push(n.summary + " " + NotificationCloseReason.toString(reason)));
            if (n.summary !== "ignored") n.tracked = true;
        }
    }
    function find(summary) { return server.trackedNotifications.values.find(n => n.summary === summary); }
    function show(n) {
        const image = n.image.startsWith("image://qsimage") ? "pixels" : n.image;
        const hints = Object.keys(n.hints).sort().map(k => k + "=" + n.hints[k]);
        return [n.summary, n.body, n.appName, n.appIcon, n.expireTimeout, NotificationUrgency.toString(n.urgency),
            n.actions.map(a => a.identifier + ":" + a.text), n.hasActionIcons, n.resident, n.transient,
            n.desktopEntry, image, n.hasInlineReply, n.inlineReplyPlaceholder, hints, n.lastGeneration].join("|");
    }
    function dump() {
        return [...server.trackedNotifications.values.map(show), closed.join(";")].join("\n");
    }
"#;

fn show_notification((n, last_generation): &(Notification, bool)) -> String {
    let image = match &n.image {
        NotificationImage::None => "",
        NotificationImage::Pixels(_) => "pixels",
        NotificationImage::Url(url) => url,
    };
    let actions: Vec<_> = n.actions.iter().map(|a| format!("{}:{}", a.identifier, a.text)).collect();
    let hints: Vec<_> = n.hints.iter().map(|(k, v)| format!("{k}={}", v.to_text().unwrap_or_default())).collect();
    [
        n.summary.clone(),
        n.body.clone(),
        n.app_name.clone(),
        n.app_icon.clone(),
        n.expire_timeout.to_string(),
        n.urgency.to_string(),
        actions.join(","),
        n.has_action_icons.to_string(),
        n.resident.to_string(),
        n.transient.to_string(),
        n.desktop_entry.clone(),
        image.to_owned(),
        n.has_inline_reply.to_string(),
        n.inline_reply_placeholder.clone(),
        hints.join(","),
        last_generation.to_string(),
    ]
    .join("|")
}

impl NotificationShell {
    fn start(bus: &TestBus) -> Self {
        let support = Support {
            persistence: true,
            body_markup: true,
            actions: true,
            image: true,
            inline_reply: true,
            extra_hints: vec!["x-one".into(), "x-two".into()],
            ..Support::default()
        };
        Self {
            server: NotificationServer::start(&bus.env, &logger().0, noop_waker(), support, "1"),
            shown: BTreeMap::new(),
            closed: Vec::new(),
        }
    }
}

impl Shell for NotificationShell {
    fn dump(&mut self) -> String {
        for event in self.server.drain() {
            match event {
                NotificationEvent::Notification { id, notification, last_generation } => {
                    if notification.summary == "ignored" {
                        self.server.dismiss(id);
                    } else {
                        self.shown.insert(id, (*notification, last_generation));
                    }
                }
                NotificationEvent::Changed(id, change) => self.shown.get_mut(&id).unwrap().0.apply(change),
                NotificationEvent::Closed(id, reason) => {
                    if let Some((notification, _)) = self.shown.remove(&id) {
                        self.closed.push(format!("{} {reason}", notification.summary));
                    }
                }
            }
        }
        let mut lines: Vec<_> = self.shown.values().map(show_notification).collect();
        lines.push(self.closed.join(";"));
        lines.join("\n")
    }

    fn run(&mut self, command: &str) {
        let (summary, command) = command.strip_prefix("find('").unwrap().split_once("').").unwrap();
        let id = *self.shown.iter().find(|(_, (n, _))| n.summary == summary).unwrap().0;
        match command {
            "dismiss()" => self.server.dismiss(id),
            "tracked = false" => self.server.dismiss(id),
            "expire()" => self.server.expire(id),
            "actions[0].invoke()" => {
                let action = self.shown[&id].0.actions[0].identifier.clone();
                self.server.begin_action(id, &action).complete(None);
            }
            "sendInlineReply('yes')" => self.server.send_inline_reply(id, "yes"),
            command => panic!("{command}"),
        }
    }
}

/// An application that sends notifications.
struct Application {
    connection: Connection,
    signals: SubscriptionId,
    /// The first id it got. The others are shown as they follow it.
    first: std::cell::Cell<Option<u32>>,
    text: std::cell::RefCell<String>,
}

impl Application {
    fn call<A: EncodeBody, R: DecodeBody>(&self, member: &str, arguments: &A) -> Result<R, rune_dbus::Error> {
        self.connection.call(
            Some(NOTIFICATIONS),
            NOTIFICATIONS_PATH,
            Some(NOTIFICATIONS),
            member,
            arguments,
            common::dbus::TIMEOUT,
        )
    }

    /// Sends one, replacing the one of an id counted from the first.
    fn notify(&self, replaces: Option<u32>, summary: &str, actions: &[&str], hints: &[(&str, Value)]) {
        let replaces = replaces.map_or(0, |id| self.first.get().unwrap_or_default() + id);
        let hints: HashMap<&str, Value> = hints.iter().cloned().collect();
        let id: u32 = self
            .call("Notify", &("app", replaces, "icon", summary, "<b>body</b>", actions.to_vec(), hints, 5000))
            .unwrap();
        let first = self.first.get().unwrap_or_else(|| {
            self.first.set(Some(id));
            id
        });
        *self.text.borrow_mut() += &format!("notified {}\n", id - first);
    }

    /// The signals that came since the last time.
    fn take(&self) -> String {
        self.connection.pump_incoming().unwrap();
        while let Some(signal) = self.connection.try_next_signal(self.signals) {
            let mut arguments = common::dbus::values(&mut signal.decoder(), &signal.header.signature);
            let id = arguments.remove(0).as_u32().unwrap().wrapping_sub(self.first.get().unwrap());
            let rest: Vec<_> = arguments.iter().map(common::dbus::show).collect();
            let member = signal.header.member.as_deref().unwrap();
            *self.text.borrow_mut() += &format!("signal {member} {id} {}\n", rest.join(", "));
        }
        std::mem::take(&mut self.text.borrow_mut())
    }
}

fn pixmap(width: i32, bytes: usize) -> Value {
    Value::Struct(vec![
        width.into(),
        2.into(),
        (width * 4).into(),
        true.into(),
        8.into(),
        4.into(),
        vec![7u8; bytes].into(),
    ])
}

fn application(bus: &TestBus) -> Application {
    let connection = bus.connect();
    let signals = connection
        .subscribe(MatchRule::signal().interface(NOTIFICATIONS).path(NOTIFICATIONS_PATH), common::dbus::TIMEOUT)
        .unwrap();
    let app = Application { connection, signals, first: Default::default(), text: Default::default() };
    let begin = std::time::Instant::now();
    while !app.connection.name_has_owner(NOTIFICATIONS, common::dbus::TIMEOUT).unwrap() {
        assert!(begin.elapsed() < common::dbus::TIMEOUT);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app
}

fn notifications_scenario(bus: &TestBus, start: Start) -> String {
    let mut shell = start(bus);
    let app = application(bus);
    let mut t = Transcript { shell: &mut *shell, text: String::new() };
    let capabilities: Vec<String> = app.call("GetCapabilities", &()).unwrap();
    let (name, vendor, _, version): (String, String, String, String) = app.call("GetServerInformation", &()).unwrap();
    t.text += &format!("{capabilities:?} {name} {vendor} {version}\n");

    let mut step = |name: &str, action: &dyn Fn()| {
        t.step(name, &[], action);
        t.text += &app.take();
    };
    step("nothing", &|| {});
    step("plain", &|| app.notify(None, "plain", &[], &[]));
    step("not tracked", &|| app.notify(None, "ignored", &[], &[]));
    step("hints", &|| {
        let hints = [
            ("urgency", 2u8.into()),
            ("resident", true.into()),
            ("transient", 1u32.into()),
            ("desktop-entry", "org.app".into()),
            ("action-icons", "false".into()),
            ("image-path", "file:///a.png".into()),
            ("x", 12i64.into()),
        ];
        app.notify(None, "hints", &["default", "Open", "other", "Other"], &hints);
    });
    step("replaced", &|| app.notify(Some(0), "again", &["a", "A", "inline-reply", "Say", "b", "B"], &[]));
    step("odd actions", &|| app.notify(Some(0), "again", &["a", "A", "b"], &[("urgency", 0u8.into())]));
    step("fewer actions", &|| app.notify(Some(0), "again", &["a", "Ah", "inline-reply", "Say"], &[]));
    step("replacing one that never was", &|| app.notify(Some(400), "new", &[], &[]));
    step("pixels", &|| {
        let hints = [("image-data", pixmap(2, 16)), ("image-path", "file:///unused".into())];
        app.notify(None, "pixels", &[], &hints);
        app.notify(None, "bad pixels", &[], &[("icon_data", pixmap(2, 3)), ("image_path", "face-smile".into())]);
        app.notify(None, "no name", &[], &[("image-path", "".into())]);
    });
    step("closed by the application", &|| {
        app.call::<_, ()>("CloseNotification", &(app.first.get().unwrap() + 3,)).unwrap();
        app.call::<_, ()>("CloseNotification", &(77u32,)).unwrap();
    });
    step("wrong arguments", &|| {
        let error = app.call::<_, ()>("CloseNotification", &("text",)).unwrap_err();
        *app.text.borrow_mut() += &format!("{}\n", error.error_name().unwrap());
        let error = app.call::<_, ()>("Nothing", &()).unwrap_err();
        *app.text.borrow_mut() += &format!("{}\n", error.error_name().unwrap());
    });
    for command in [
        "find('hints').actions[0].invoke()",
        "find('hints').expire()",
        "find('again').actions[0].invoke()",
        "find('pixels').dismiss()",
        "find('bad pixels').tracked = false",
    ] {
        t.run(command, &[]);
        t.text += &app.take();
    }
    let mut step = |name: &str, action: &dyn Fn()| {
        t.step(name, &[], action);
        t.text += &app.take();
    };
    step("replies", &|| {
        app.notify(None, "ask", &["inline-reply", "Answer"], &[]);
        app.notify(
            None,
            "ask twice",
            &["inline-reply", "Answer", "inline-reply", "Again"],
            &[("resident", true.into())],
        );
    });
    for command in ["ask", "ask twice", "no name"] {
        t.run(&format!("find('{command}').sendInlineReply('yes')"), &[]);
        t.text += &app.take();
    }
    t.text
}

scenario!(
    notifications,
    notifications_cpp,
    NotificationShell::start,
    |bus| CppShell::start(bus, "import Quickshell.Services.Notifications", NOTIFICATIONS_QML),
    notifications_scenario
);

/// The C++ runtime keeps the reply field that a replaced notification had.
#[test]
fn replaced_notification_loses_its_reply() {
    let Some(bus) = TestBus::new() else { return };
    let mut shell = NotificationShell::start(&bus);
    let app = application(&bus);
    app.notify(None, "one", &["inline-reply", "Say"], &[]);
    settled(&mut shell);
    app.notify(Some(0), "one", &["a", "A"], &[]);
    let text = settled(&mut shell);
    assert!(text.contains("|a:A|false|false|false|||false|||false"), "{text}");
}

const ITEM: &str = "org.kde.StatusNotifierItem";
const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";

struct TrayShell {
    tray: Tray,
    items: Vec<(String, TrayItem)>,
    menus: BTreeMap<String, BTreeMap<i32, MenuEntry>>,
    submenu: Option<i32>,
}

const TRAY_QML: &str = r#"
    property var opener: null
    property var submenu: null
    Component { id: openers; QsMenuOpener {} }
    function find(id) { return SystemTray.items.values.find(i => i.id === id); }
    function open(id) { opener = openers.createObject(root, { menu: find(id).menu }); }
    function openSubmenu() {
        submenu = openers.createObject(root, { menu: opener.children.values.find(e => e.hasChildren) });
    }
    function close() { submenu.destroy(); submenu = null; opener.destroy(); opener = null; }
    function image(url) { return url.startsWith("image://qs") ? "drawn" : url; }
    function showItem(i) {
        return [i.id, i.title, i.status, i.category, image(i.icon), i.tooltipTitle,
            i.tooltipDescription, i.hasMenu, i.onlyMenu].join("|");
    }
    function showEntry(e) {
        const check = ["Unchecked", "PartiallyChecked", "Checked"][e.checkState];
        return ["", e.text, e.enabled, e.isSeparator, image(e.icon), QsMenuButtonType.toString(e.buttonType), check,
            e.hasChildren].join("|");
    }
    function entries(list, depth) {
        const lines = [];
        for (const e of list.values) {
            lines.push("-".repeat(depth) + showEntry(e));
            if (submenu?.menu === e) lines.push(...entries(submenu.children, depth + 1));
        }
        return lines;
    }
    function dump() {
        return [...SystemTray.items.values.map(showItem), ...(opener ? entries(opener.children, 1) : [])].join("\n");
    }
"#;

impl TrayShell {
    fn start(bus: &TestBus) -> Self {
        Self {
            tray: Tray::start(&bus.env, &logger().0, noop_waker()),
            items: Vec::new(),
            menus: BTreeMap::new(),
            submenu: None,
        }
    }

    fn entries(&self, menu: &BTreeMap<i32, MenuEntry>, parent: i32, depth: usize, lines: &mut Vec<String>) {
        for id in &menu[&parent].children {
            let e = &menu[id];
            let icon = match &e.icon {
                MenuIcon::None => "",
                MenuIcon::Url(url) => url,
                MenuIcon::Png(_) => "drawn",
            };
            lines.push(format!(
                "{}|{}|{}|{}|{icon}|{}|{}|{}",
                "-".repeat(depth),
                e.text,
                e.enabled,
                e.is_separator,
                e.button_type,
                e.check_state,
                e.has_children
            ));
            if self.submenu == Some(*id) {
                self.entries(menu, *id, depth + 1, lines);
            }
        }
    }
}

impl Shell for TrayShell {
    fn dump(&mut self) -> String {
        for event in self.tray.drain() {
            match event {
                TrayEvent::ItemAdded(key, item) => {
                    let position = item.insert_position(&self.items.iter().map(|(_, item)| item).collect::<Vec<_>>());
                    self.items.insert(position, (key, *item));
                }
                TrayEvent::ItemRemoved(key) => self.items.retain(|(k, _)| *k != key),
                TrayEvent::ItemChanged(key, change) => {
                    self.items.iter_mut().find(|(k, _)| *k == key).unwrap().1.apply(change);
                }
                TrayEvent::MenuAdded(key) => {
                    // As the menu does in QML when it is shown.
                    self.tray.entry_opened(&key, 0);
                    assert!(self.menus.insert(key, BTreeMap::new()).is_none());
                }
                TrayEvent::MenuRemoved(key) => _ = self.menus.remove(&key).unwrap(),
                TrayEvent::EntryAdded(key, id, entry) => {
                    let menu = self.menus.get_mut(&key).unwrap();
                    assert!(entry.children.iter().all(|child| menu.contains_key(child)));
                    menu.insert(id, *entry);
                }
                TrayEvent::EntryRemoved(key, id) => _ = self.menus.get_mut(&key).unwrap().remove(&id).unwrap(),
                TrayEvent::EntryChanged(key, id, change) => {
                    self.menus.get_mut(&key).unwrap().get_mut(&id).unwrap().apply(change);
                }
                TrayEvent::LayoutUpdated(..) => {}
            }
        }
        let mut lines: Vec<_> = self
            .items
            .iter()
            .map(|(_, i)| {
                let icon = match &i.icon {
                    // The C++ runtime has a picture for these as well, which it can't draw.
                    TrayIcon::None | TrayIcon::Drawn(..) => "drawn",
                    TrayIcon::Url(url) => url,
                };
                let (status, category) = (i.status as u8, i.category as u8);
                format!(
                    "{}|{}|{status}|{category}|{icon}|{}|{}|{}|{}",
                    i.id, i.title, i.tooltip_title, i.tooltip_description, i.has_menu, i.only_menu
                )
            })
            .collect();
        for menu in self.menus.values().filter(|menu| !menu.is_empty()) {
            self.entries(menu, 0, 1, &mut lines);
        }
        lines.join("\n")
    }

    fn run(&mut self, command: &str) {
        let find = |id: &str| self.items.iter().find(|(_, item)| item.id == id).unwrap().0.clone();
        let id = command.split('\'').nth(1).unwrap_or_default();
        match command.split_once("').").map_or(command, |(_, command)| command) {
            "activate()" => self.tray.activate(&find(id), None),
            "secondaryActivate()" => self.tray.secondary_activate(&find(id)),
            "scroll(-3, true)" => self.tray.scroll(&find(id), -3, true),
            "scroll(5, false)" => self.tray.scroll(&find(id), 5, false),
            "openSubmenu()" => {
                self.submenu = Some(4);
                self.tray.entry_opened(&find("one"), 4);
            }
            "close()" => {
                self.submenu = None;
                self.tray.entry_closed(&find("one"), 4);
                self.tray.entry_closed(&find("one"), 0);
                self.tray.close_menu(&find("one"));
            }
            "opener.children.values[0].triggered()" => self.tray.entry_triggered(&find("one"), 1),
            open if open.starts_with("open(") => {
                self.tray.open_menu(&find(id));
            }
            command => panic!("{command}"),
        }
    }
}

fn array(signature: &'static str, items: Vec<Value>) -> Value {
    Value::Array(Signature::from_static(signature), items)
}

fn icon_pixmaps() -> Value {
    let pixmap = Value::Struct(vec![1.into(), 1.into(), vec![255u8, 1, 2, 3].into()]);
    array("(iiay)", vec![pixmap])
}

fn entry(id: i32, properties: &[(&str, Value)], children: Vec<Value>) -> Value {
    Value::Struct(vec![id.into(), dict(properties), array("v", children)])
}

fn menu_layout(second: bool) -> Value {
    let submenu = |children| entry(4, &[("label", "Sub".into()), ("children-display", "submenu".into())], children);
    let mut children = vec![
        entry(1, &[("label", "_Open __ it_".into()), ("icon-name", "document-open".into())], vec![]),
        entry(2, &[("type", "separator".into())], vec![]),
        entry(3, &[("label", "Check".into()), ("toggle-type", "checkmark".into()), ("toggle-state", 1.into())], vec![]),
        entry(5, &[("label", "Hidden".into()), ("visible", false.into())], vec![]),
    ];
    if second {
        children.remove(0);
        children.insert(0, submenu(vec![entry(8, &[("label", "Other".into())], vec![])]));
        children.push(entry(9, &[("label", "Last".into()), ("icon-data", vec![1u8, 2].into())], vec![]));
    } else {
        children.push(submenu(vec![
            entry(6, &[("label", "Radio".into()), ("toggle-type", "radio".into()), ("enabled", false.into())], vec![]),
            entry(7, &[("label", "Odd".into()), ("toggle-type", "knob".into()), ("toggle-state", 7.into())], vec![]),
        ]));
    }
    entry(0, &[("children-display", "submenu".into())], children)
}

fn tray_scenario(bus: &TestBus, start: Start) -> String {
    let register =
        |mock: &Mock, name: &str| mock.call(WATCHER, "/StatusNotifierWatcher", "RegisterStatusNotifierItem", name);
    let item = |id: &str| {
        vec![
            ("Id", id.into()),
            ("Title", "Title".into()),
            ("Status", "Active".into()),
            ("Category", "Communications".into()),
            ("IconName", "mail".into()),
        ]
    };
    let one = Mock::new(bus, "");
    one.object(ITEM_PATH, ITEM, &[item("one"), vec![("Menu", ObjectPath::from_static("/Menu").into())]].concat());
    one.object("/Menu", MENU, &[("IconThemePath", vec!["/icons".to_owned(), "/more".to_owned()].into())]);
    one.accepts(ITEM, &["Activate", "Scroll"]);
    one.accepts(MENU, &["Event"]);
    one.method(MENU, "AboutToShow", |_, _| Ok((true,)));
    let second = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let use_second = second.clone();
    one.raw_method(MENU, "GetLayout", move |_, _| {
        let second = second.load(std::sync::atomic::Ordering::Relaxed);
        Ok(common::dbus::encode_values(&[1u32.into(), menu_layout(second)]))
    });
    let one = one.start();
    let pixmaps = Mock::new(bus, "org.example.Pixmaps");
    let tooltip = Value::Struct(vec!["".into(), icon_pixmaps(), "Tip".into(), "More of it".into()]);
    let more = vec![("IconPixmap", icon_pixmaps()), ("ToolTip", tooltip), ("ItemIsMenu", true.into())];
    let mut two = [item("Two"), more].concat();
    two.retain(|(name, _)| *name != "IconName" && *name != "Category");
    pixmaps.object("/two", ITEM, &two);
    let pixmaps = pixmaps.start();
    let broken = Mock::new(bus, "").start();

    let mut shell = start(bus);
    let mut t = Transcript { shell: &mut *shell, text: String::new() };
    t.step("an item by its name alone", &[], || register(&one, &one.unique_name()));
    t.step("one of another application", &[], || register(&one, "org.example.Pixmaps/two"));
    t.step("again, and some that aren't there", &[], || {
        register(&one, &one.unique_name());
        register(&one, "org.example.Nobody");
        register(&broken, "/nothing");
    });
    let set = |mock: &Mock, path: &str, signal: &str, changes: &[(&str, Value)]| {
        for (name, value) in changes {
            mock.put(path, ITEM, name, value.clone());
        }
        mock.emit(path, ITEM, signal, &());
    };
    t.step("new icons", &[], || {
        set(&one, ITEM_PATH, "NewIcon", &[("IconName", "mail-new".into()), ("IconThemePath", "/theme".into())]);
        set(&pixmaps, "/two", "NewIcon", &[("IconName", "two".into())]);
    });
    t.step("overlays", &[], || set(&pixmaps, "/two", "NewOverlayIcon", &[("OverlayIconName", "over".into())]));
    t.step("the theme path is known now", &[], || {
        one.put(ITEM_PATH, ITEM, "AttentionIconName", "mail-attention".into());
        set(&one, ITEM_PATH, "NewIcon", &[]);
        set(&one, ITEM_PATH, "NewAttentionIcon", &[]);
    });
    t.step("attention", &[], || one.emit(ITEM_PATH, ITEM, "NewStatus", &("NeedsAttention",)));
    t.step("invalid status", &[], || one.emit(ITEM_PATH, ITEM, "NewStatus", &("Bored",)));
    t.step("title and tooltip", &[], || {
        set(&one, ITEM_PATH, "NewTitle", &[("Title", "Other".into())]);
        let tooltip = Value::Struct(vec!["".into(), icon_pixmaps(), "A".into(), "B".into()]);
        set(&one, ITEM_PATH, "NewToolTip", &[("ToolTip", tooltip)]);
    });
    one.take_calls();
    for command in [
        "find('one').activate()",
        "find('one').secondaryActivate()",
        "find('one').scroll(-3, true)",
        "find('one').scroll(5, false)",
        "open('one')",
        "openSubmenu()",
        "opener.children.values[0].triggered()",
    ] {
        t.run(command, &[&one]);
        // The time is part of it.
        t.text = without_times(&t.text);
    }
    t.step("the menu changes", &[&one], || {
        use_second.store(true, std::sync::atomic::Ordering::Relaxed);
        one.emit("/Menu", MENU, "LayoutUpdated", &(2u32, 0i32));
    });
    t.step("an entry changes entirely", &[&one], || {
        let all = HashMap::from([
            ("label", Value::from("Changed")),
            ("enabled", false.into()),
            ("toggle-type", "checkmark".into()),
            ("toggle-state", 0.into()),
        ]);
        let shown = HashMap::from([("label", Value::from("Shown")), ("visible", true.into())]);
        let none = Vec::<(i32, Vec<String>)>::new();
        one.emit("/Menu", MENU, "ItemsPropertiesUpdated", &(vec![(3i32, all), (5, shown)], none));
        let removed = vec![(9i32, vec!["icon-data"])];
        one.emit("/Menu", MENU, "ItemsPropertiesUpdated", &(Vec::<(i32, HashMap<&str, Value>)>::new(), removed));
    });
    t.run("close()", &[&one]);
    t.text = without_times(&t.text);
    t.step("an application ends", &[], || drop(one));
    t.step("another gives up its name", &[], || pixmaps.disown("org.example.Pixmaps"));
    t.text
}

/// A transcript without the timestamps of its events.
fn without_times(text: &str) -> String {
    let mut parts = text.split("U32(");
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |text, part| {
        let (number, rest) = part.split_once(')').unwrap();
        text + "U32(" + if number.len() >= 10 { "TIME" } else { number } + ")" + rest
    })
}

scenario!(
    tray,
    tray_cpp,
    TrayShell::start,
    |bus| CppShell::start(bus, "import Quickshell.Services.SystemTray", TRAY_QML),
    tray_scenario
);

const BLUEZ: &str = "org.bluez";
const OBJECT_MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
const ADAPTER: &str = "org.bluez.Adapter1";
const BLUEZ_DEVICE: &str = "org.bluez.Device1";
const BATTERY: &str = "org.bluez.Battery1";

struct BluetoothShell {
    bluetooth: Bluetooth,
    default: Option<String>,
    adapters: BTreeMap<String, Adapter>,
    devices: BTreeMap<String, dux_services::bluetooth::Device>,
}

impl BluetoothShell {
    fn start(bus: &TestBus) -> Self {
        Self {
            bluetooth: Bluetooth::start(&bus.env, &logger().0, noop_waker()),
            default: None,
            adapters: BTreeMap::new(),
            devices: BTreeMap::new(),
        }
    }
}

const BLUETOOTH_QML: &str = r#"
    property var adapter: Bluetooth.defaultAdapter
    property var device: Bluetooth.devices.values.find(d => d.address === "AA")
    function showAdapter(a) {
        return [a.dbusPath, a.adapterId, a.name, a.enabled, BluetoothAdapterState.toString(a.state), a.discoverable,
            a.discoverableTimeout, a.discovering, a.pairable, a.pairableTimeout, a.devices.values.length].join("|");
    }
    function showDevice(d) {
        return [d.dbusPath, d.address, d.name, d.deviceName, d.icon, BluetoothDeviceState.toString(d.state), d.connected,
            d.paired, d.bonded, d.pairing, d.trusted, d.blocked, d.wakeAllowed, d.batteryAvailable,
            d.battery.toFixed(3), d.adapter?.adapterId ?? "none"].join("|");
    }
    function dump() {
        const adapters = Bluetooth.adapters.values.map(showAdapter), devices = Bluetooth.devices.values.map(showDevice);
        return [adapter?.adapterId ?? "none", ...adapters.sort(), ...devices.sort()].join("\n");
    }
"#;

impl Shell for BluetoothShell {
    fn dump(&mut self) -> String {
        for event in self.bluetooth.drain() {
            match event {
                BluetoothEvent::AdapterAdded(path, adapter) => assert!(self.adapters.insert(path, adapter).is_none()),
                BluetoothEvent::AdapterRemoved(path) => _ = self.adapters.remove(&path).unwrap(),
                BluetoothEvent::AdapterChanged(path, change) => self.adapters.get_mut(&path).unwrap().apply(change),
                BluetoothEvent::DefaultAdapterChanged(path) => self.default = path,
                BluetoothEvent::DeviceAdded(path, device) => assert!(self.devices.insert(path, *device).is_none()),
                BluetoothEvent::DeviceRemoved(path) => _ = self.devices.remove(&path).unwrap(),
                BluetoothEvent::DeviceChanged(path, change) => self.devices.get_mut(&path).unwrap().apply(change),
            }
        }
        let id = |path: &str| path.rsplit('/').next().unwrap().to_owned();
        let mut lines = vec![self.default.as_deref().map_or("none".into(), id)];
        for (path, a) in &self.adapters {
            let devices = self.devices.values().filter(|d| d.adapter == *path).count();
            lines.push(format!(
                "{path}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{devices}",
                id(path),
                a.name,
                a.enabled,
                a.state,
                a.discoverable,
                a.discoverable_timeout,
                a.discovering,
                a.pairable,
                a.pairable_timeout
            ));
        }
        for (path, d) in &self.devices {
            let adapter = if self.adapters.contains_key(&d.adapter) { id(&d.adapter) } else { "none".into() };
            lines.push(format!(
                "{path}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{:.3}|{adapter}",
                d.address,
                d.name,
                d.device_name,
                d.icon,
                d.state,
                d.connected,
                d.paired,
                d.bonded,
                d.pairing,
                d.trusted,
                d.blocked,
                d.wake_allowed,
                d.battery_available,
                d.battery
            ));
        }
        lines.join("\n")
    }

    fn run(&mut self, command: &str) {
        let bluetooth = &self.bluetooth;
        let adapter = self.default.clone().unwrap_or_default();
        let device = self.devices.iter().find(|(_, d)| d.address == "AA").map(|(path, _)| path.clone());
        let device = device.unwrap_or_default();
        match command {
            "adapter.enabled = false" => bluetooth.set_enabled(&adapter, false),
            "adapter.enabled = true" => bluetooth.set_enabled(&adapter, true),
            "adapter.discoverable = true" => bluetooth.set_discoverable(&adapter, true),
            "adapter.discoverableTimeout = 30" => bluetooth.set_discoverable_timeout(&adapter, 30),
            "adapter.discovering = true" => bluetooth.set_discovering(&adapter, true),
            "adapter.discovering = false" => bluetooth.set_discovering(&adapter, false),
            "adapter.pairable = false" => bluetooth.set_pairable(&adapter, false),
            "adapter.pairableTimeout = 5" => bluetooth.set_pairable_timeout(&adapter, 5),
            "device.connect()" => bluetooth.connect(&device),
            "device.disconnect()" => bluetooth.disconnect(&device),
            "device.connected = true" => bluetooth.set_connected(&device, true),
            "device.trusted = true" => bluetooth.set_trusted(&device, true),
            "device.blocked = true" => bluetooth.set_blocked(&device, true),
            "device.name = 'Mine'" => bluetooth.set_name(&device, "Mine"),
            "device.wakeAllowed = true" => bluetooth.set_wake_allowed(&device, true),
            "device.pair()" => bluetooth.pair(&device),
            "device.cancelPair()" => bluetooth.cancel_pair(&device),
            "device.forget()" => bluetooth.forget(&device),
            command => panic!("{command}"),
        }
    }
}

type Objects = BTreeMap<ObjectPath, HashMap<String, HashMap<String, Value>>>;

fn interface(name: &str, properties: &[(&str, Value)]) -> (String, HashMap<String, Value>) {
    (name.to_owned(), properties.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}

fn bluetooth_scenario(bus: &TestBus, start: Start) -> String {
    let adapter = [
        ("Alias", "Laptop".into()),
        ("Powered", true.into()),
        ("PowerState", "on".into()),
        ("Discoverable", false.into()),
        ("DiscoverableTimeout", 180u32.into()),
        ("Discovering", false.into()),
        ("Pairable", true.into()),
        ("PairableTimeout", 0u32.into()),
    ];
    let device = |address: &str, adapter: &'static str| {
        [
            ("Address", address.into()),
            ("Name", "Headset".into()),
            ("Alias", "Headset".into()),
            ("Connected", false.into()),
            ("Paired", false.into()),
            ("Bonded", false.into()),
            ("Trusted", false.into()),
            ("Blocked", false.into()),
            ("WakeAllowed", false.into()),
            ("Icon", "audio-headset".into()),
            ("Adapter", ObjectPath::from_static(adapter).into()),
        ]
    };
    let (path, aa, bb) = ("/org/bluez/hci0", "/org/bluez/hci0/dev_AA", "/org/bluez/hci0/dev_BB");
    let mock = Mock::new(bus, BLUEZ);
    mock.object("/", OBJECT_MANAGER, &[]);
    mock.object(path, ADAPTER, &adapter);
    mock.object(aa, BLUEZ_DEVICE, &device("AA", path));
    mock.object(aa, BATTERY, &[("Percentage", 87u8.into())]);
    mock.object(bb, BLUEZ_DEVICE, &device("BB", path));
    let objects: Objects = [
        (path, vec![interface(ADAPTER, &adapter), interface("org.bluez.Media1", &[])]),
        (aa, vec![interface(BLUEZ_DEVICE, &device("AA", path)), interface(BATTERY, &[("Percentage", 87u8.into())])]),
        (bb, vec![interface(BLUEZ_DEVICE, &device("BB", path))]),
        ("/org/bluez", vec![interface("org.bluez.AgentManager1", &[])]),
    ]
    .into_iter()
    .map(|(path, interfaces)| (ObjectPath::new(path).unwrap(), interfaces.into_iter().collect()))
    .collect();
    mock.method(OBJECT_MANAGER, "GetManagedObjects", move |_, _| Ok((objects.clone(),)));
    mock.accepts(ADAPTER, &["StartDiscovery", "StopDiscovery", "RemoveDevice"]);
    mock.accepts(BLUEZ_DEVICE, &["Connect", "CancelPairing"]);
    let mock = mock.start();

    let mut shell = start(bus);
    let mut t = Transcript { shell: &mut *shell, text: String::new() };
    t.step("start", &[], || {});
    mock.take_calls();
    for command in [
        "adapter.discoverable = true",
        "adapter.discoverable = true",
        "adapter.discoverableTimeout = 30",
        "adapter.discovering = false",
        "adapter.discovering = true",
        "adapter.pairable = false",
        "adapter.pairableTimeout = 5",
        "adapter.enabled = false",
    ] {
        t.run(command, &[&mock]);
    }
    t.step("discovering", &[], || mock.set(path, ADAPTER, &[("Discovering", true.into())]));
    t.run("adapter.discovering = false", &[&mock]);
    t.step("blocked", &[], || mock.set(path, ADAPTER, &[("PowerState", "off-blocked".into())]));
    t.run("adapter.enabled = true", &[&mock]);
    for (state, valid) in [("off-enabling", true), ("on-disabling", true), ("asleep", false)] {
        let name = if valid { "power state" } else { "invalid power state" };
        t.step(name, &[], || mock.set(path, ADAPTER, &[("PowerState", state.into())]));
    }
    for command in [
        "device.trusted = true",
        "device.blocked = true",
        "device.name = 'Mine'",
        "device.wakeAllowed = true",
        "device.disconnect()",
        "device.connect()",
        "device.connected = true",
    ] {
        t.run(command, &[&mock]);
    }
    t.step("connected", &[], || mock.set(aa, BLUEZ_DEVICE, &[("Connected", true.into())]));
    // It is not allowed to.
    t.run("device.disconnect()", &[&mock]);
    t.run("device.connected = true", &[&mock]);
    t.run("device.cancelPair()", &[&mock]);
    t.run("device.pair()", &[&mock]);
    t.step("paired", &[], || {
        let changes = [("Paired", true.into()), ("Bonded", true.into())];
        mock.set(aa, BLUEZ_DEVICE, &changes);
        mock.set(aa, BATTERY, &[("Percentage", 50u8.into())]);
    });
    t.run("device.pair()", &[&mock]);
    t.run("device.forget()", &[&mock]);
    let object = |path: &str| ObjectPath::new(path).unwrap();
    let removed = |path: &str, interfaces: &[&str]| {
        mock.emit("/", OBJECT_MANAGER, "InterfacesRemoved", &(object(path), interfaces.to_vec()));
    };
    let added = |path: &str, interfaces: Vec<(String, HashMap<String, Value>)>| {
        let interfaces: HashMap<_, _> = interfaces.into_iter().collect();
        mock.emit("/", OBJECT_MANAGER, "InterfacesAdded", &(object(path), interfaces));
    };
    t.step("no battery", &[], || removed(aa, &[BATTERY]));
    t.step("a battery again", &[], || added(aa, vec![interface(BATTERY, &[("Percentage", 100u8.into())])]));
    t.step("a device is gone", &[], || removed(aa, &[BLUEZ_DEVICE, BATTERY]));
    t.step("a device of an adapter to come", &[], || {
        let other = "/org/bluez/hci1/dev_CC";
        mock.object(other, BLUEZ_DEVICE, &device("CC", "/org/bluez/hci1"));
        added(other, vec![interface(BLUEZ_DEVICE, &device("CC", "/org/bluez/hci1"))]);
    });
    t.step("the adapter", &[], || {
        mock.object("/org/bluez/hci1", ADAPTER, &adapter);
        added("/org/bluez/hci1", vec![interface(ADAPTER, &adapter)]);
    });
    t.step("the first adapter is gone", &[], || {
        removed(bb, &[BLUEZ_DEVICE]);
        removed(path, &[ADAPTER]);
    });
    t.text
}

scenario!(
    bluetooth,
    bluetooth_cpp,
    BluetoothShell::start,
    |bus| CppShell::start(bus, "import Quickshell.Bluetooth", BLUETOOTH_QML),
    bluetooth_scenario
);

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const NM_WIRED: &str = "org.freedesktop.NetworkManager.Device.Wired";
const NM_WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const NM_AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const NM_ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const NM_SETTINGS: &str = "org.freedesktop.NetworkManager.Settings.Connection";

struct NetworkShell {
    networks: Networks,
    state: Networking,
    devices: BTreeMap<String, dux_services::network::Device>,
    shown: BTreeMap<NetworkId, dux_services::network::Network>,
    settings: BTreeMap<String, NmSettings>,
    failures: Vec<String>,
}

const NETWORK_QML: &str = r#"
    property var failures: []
    property var seen: []
    function device(name) { return Networking.devices.values.find(d => d.name === name); }
    function network(name) {
        for (const d of Networking.devices.values) for (const n of d.networks.values) if (n.name === name) return n;
    }
    function profile(id) {
        for (const d of Networking.devices.values) for (const n of d.networks.values) for (const s of n.nmSettings)
            if (s.id === id) return s;
    }
    function showDevice(d) {
        const wifi = d.type === DeviceType.Wifi;
        const more = wifi ? [WifiDeviceMode.toString(d.mode), d.scannerEnabled] : [d.linkSpeed, d.hasLink];
        return [DeviceType.toString(d.type), d.name, d.address, d.connected, ConnectionState.toString(d.state),
            d.nmManaged, d.autoconnect, ...more].join("|");
    }
    function showNetwork(d, n) {
        if (!seen.includes(n)) {
            seen.push(n);
            n.connectionFailed.connect(reason => failures.push(ConnectionFailReason.toString(reason)));
        }
        const wifi = d.type === DeviceType.Wifi;
        const more = wifi ? [n.signalStrength.toFixed(2), WifiSecurityType.toString(n.security)] : [];
        return ["-" + n.name, n.connected, n.known, ConnectionState.toString(n.state), n.stateChanging,
            n.nmSettings.map(s => s.id + "/" + s.uuid).sort().join(), ...more].join("|");
    }
    function dump() {
        const n = Networking;
        const lines = [[NetworkBackendType.toString(n.backend), n.wifiEnabled, n.wifiHardwareEnabled,
            n.canCheckConnectivity, n.connectivityCheckEnabled, NetworkConnectivity.toString(n.connectivity)].join("|")];
        const byName = (a, b) => a.name < b.name ? -1 : 1;
        for (const d of [...n.devices.values].sort(byName)) {
            lines.push(showDevice(d));
            for (const net of [...d.networks.values].sort(byName)) lines.push(showNetwork(d, net));
        }
        lines.push(...failures);
        return lines.join("\n");
    }
"#;

impl NetworkShell {
    fn start(bus: &TestBus) -> Self {
        Self {
            networks: Networks::start(&bus.env, &logger().0, noop_waker()),
            state: Networking::default(),
            devices: BTreeMap::new(),
            shown: BTreeMap::new(),
            settings: BTreeMap::new(),
            failures: Vec::new(),
        }
    }
}

impl Shell for NetworkShell {
    fn dump(&mut self) -> String {
        for event in self.networks.drain() {
            match event {
                NetworkEvent::Changed(change) => self.state.apply(change),
                NetworkEvent::DeviceAdded(path, device) => assert!(self.devices.insert(path, *device).is_none()),
                NetworkEvent::DeviceChanged(path, change) => self.devices.get_mut(&path).unwrap().apply(change),
                NetworkEvent::DeviceRemoved(path) => _ = self.devices.remove(&path).unwrap(),
                NetworkEvent::NetworkAdded(id, network) => {
                    assert!(self.devices.contains_key(&id.device));
                    assert!(network.nm_settings.iter().all(|path| self.settings.contains_key(path)));
                    assert!(self.shown.insert(id, *network).is_none());
                }
                NetworkEvent::NetworkChanged(id, change) => self.shown.get_mut(&id).unwrap().apply(change),
                NetworkEvent::NetworkRemoved(id) => _ = self.shown.remove(&id).unwrap(),
                NetworkEvent::ConnectionFailed(_, reason) => self.failures.push(reason.to_string()),
                NetworkEvent::SettingsAdded(path, settings) => {
                    assert!(self.settings.insert(path, settings).is_none());
                }
                NetworkEvent::SettingsChanged(path, change) => self.settings.get_mut(&path).unwrap().apply(change),
                NetworkEvent::SettingsRemoved(path) => _ = self.settings.remove(&path).unwrap(),
            }
        }
        let s = &self.state;
        let mut lines = vec![format!(
            "{}|{}|{}|{}|{}|{}",
            s.backend,
            s.wifi_enabled,
            s.wifi_hardware_enabled,
            s.can_check_connectivity,
            s.connectivity_check_enabled,
            s.connectivity
        )];
        let mut devices: Vec<_> = self.devices.iter().collect();
        devices.sort_by_key(|(_, device)| &device.name);
        for (path, d) in devices {
            let wifi = d.kind == DeviceType::Wifi;
            let more = if wifi {
                format!("{}|{}", d.mode, d.scanner_enabled)
            } else {
                format!("{}|{}", d.link_speed, d.has_link)
            };
            let (managed, autoconnect) = (d.nm_managed, d.autoconnect);
            lines.push(format!(
                "{}|{}|{}|{}|{}|{managed}|{autoconnect}|{more}",
                d.kind, d.name, d.address, d.connected, d.state
            ));
            for (_, n) in self.shown.iter().filter(|(id, _)| id.device == *path) {
                let more = if wifi { format!("|{:.2}|{}", n.signal_strength, n.security) } else { String::new() };
                let settings = n.nm_settings.iter().map(|path| &self.settings[path]);
                let mut settings: Vec<_> = settings.map(|s| format!("{}/{}", s.id, s.uuid)).collect();
                settings.sort();
                let (state, changing, settings) = (n.state, n.state_changing, settings.join(","));
                lines.push(format!("-{}|{}|{}|{state}|{changing}|{settings}{more}", n.name, n.connected, n.known));
            }
        }
        lines.extend_from_slice(&self.failures);
        lines.join("\n")
    }

    fn run(&mut self, command: &str) {
        let networks = &self.networks;
        let name = command.split('\'').nth(1).unwrap_or_default();
        let device = || self.devices.iter().find(|(_, device)| device.name == name).unwrap().0.as_str();
        let network = || self.shown.iter().find(|(_, network)| network.name == name).unwrap().0;
        let profile = |id: &str| self.settings.iter().find(|(_, settings)| settings.id == id).unwrap().0.as_str();
        match command.split_once("').").map_or(command, |(_, command)| command) {
            "Networking.wifiEnabled = false" => networks.set_wifi_enabled(false),
            "Networking.connectivityCheckEnabled = true" => networks.set_connectivity_check_enabled(true),
            "Networking.checkConnectivity()" => networks.check_connectivity(),
            "autoconnect = false" => networks.set_autoconnect(device(), false),
            "nmManaged = false" => networks.set_nm_managed(device(), false),
            "scannerEnabled = true" => networks.set_scanner_enabled(device(), true),
            "scannerEnabled = false" => networks.set_scanner_enabled(device(), false),
            "disconnect()" if command.starts_with("device") => networks.disconnect_device(device()),
            "disconnect()" => networks.disconnect(network()),
            "connect()" => networks.connect(network()),
            "connectWithPsk('secret')" => networks.connect_with_psk(network(), "secret"),
            "connectWithSettings(profile('Home old'))" => {
                networks.connect_with_settings(network(), profile("Home old"));
            }
            "forget()" if command.starts_with("network") => networks.forget(network()),
            "forget()" => networks.forget_settings(profile(name)),
            "clearSecrets()" => networks.clear_secrets(profile(name)),
            "write(changes)" => {
                let text = |text: &str| Variant::String(text.into());
                let list = |items: Vec<Variant>| Variant::List(items);
                let address = list(vec![text("a"), Variant::Int(64), text("b")]);
                let changes = [
                    ("connection", vec![("id", Some(text("Renamed"))), ("autoconnect", Some(Variant::Bool(false)))]),
                    ("802-11-wireless", vec![("ssid", Some(text("Home"))), ("mtu", Some(Variant::Int(9)))]),
                    ("802-11-wireless-security", vec![("key-mgmt", None)]),
                    (
                        "ipv4",
                        vec![
                            ("dns", Some(list(vec![Variant::Int(1), Variant::Int(2)]))),
                            ("addresses", Some(text("wrong"))),
                            ("dns-search", Some(list(vec![text("example.org")]))),
                        ],
                    ),
                    ("ipv6", vec![("addresses", Some(list(vec![address])))]),
                ];
                let changes = changes.into_iter().map(|(group, changes)| {
                    (group.to_owned(), changes.into_iter().map(|(key, value)| (key.to_owned(), value)).collect())
                });
                networks.write_settings(profile(name), changes.collect());
            }
            command => panic!("{command}"),
        }
    }
}

type Settings = HashMap<String, HashMap<String, Value>>;

/// A profile of a wireless network, or a wired one without an SSID.
fn profile(id: &str, ssid: &str, timestamp: u64, security: &[(&str, Value)]) -> Settings {
    let mut groups = vec![interface(
        "connection",
        &[("id", id.into()), ("uuid", format!("uuid-{id}").into()), ("timestamp", timestamp.into())],
    )];
    if !ssid.is_empty() {
        groups.push(interface(
            "802-11-wireless",
            &[("ssid", ssid.as_bytes().to_vec().into()), ("mode", "infrastructure".into())],
        ));
    }
    if !security.is_empty() {
        groups.push(interface("802-11-wireless-security", security));
    }
    groups.into_iter().collect()
}

const SCAN: &str = "> /device/2 RequestScan({})\n";

fn network_scenario(bus: &TestBus, start: Start) -> String {
    let object = |path: &str| ObjectPath::new(path).unwrap();
    let paths = |paths: &[&str]| -> Value {
        array("o", paths.iter().map(|path| ObjectPath::new(*path).unwrap().into()).collect())
    };
    let (eth, wlan, other) = ("/device/1", "/device/2", "/device/3");
    let device = |name: &str, kind: u32, state: u32, flags: u32, settings: &[&str]| {
        [
            ("Interface", name.into()),
            ("HwAddress", "AA:BB:CC:DD:EE:FF".into()),
            ("Managed", true.into()),
            ("State", state.into()),
            ("Autoconnect", true.into()),
            ("AvailableConnections", paths(settings)),
            ("ActiveConnection", object("/").into()),
            ("InterfaceFlags", flags.into()),
            ("DeviceType", kind.into()),
        ]
    };
    let access_point = |ssid: &str, strength: u8, flags: u32, rsn: u32| {
        [
            ("Ssid", ssid.as_bytes().to_vec().into()),
            ("Strength", strength.into()),
            ("Flags", flags.into()),
            ("WpaFlags", 0u32.into()),
            ("RsnFlags", rsn.into()),
            ("Mode", 2u32.into()),
        ]
    };
    let manager = [
        ("WirelessEnabled", true.into()),
        ("WirelessHardwareEnabled", true.into()),
        ("Connectivity", 2u32.into()),
        ("ConnectivityCheckAvailable", true.into()),
        ("ConnectivityCheckEnabled", false.into()),
    ];
    let psk = |key: &str| [("key-mgmt", Value::from(key))];
    let mock = Mock::new(bus, NM);
    mock.object(NM_PATH, NM, &manager);
    mock.object(eth, NM_DEVICE, &device("eth0", 1, 30, 0x10003, &["/settings/1"]));
    mock.object(eth, NM_WIRED, &[("Speed", 1000u32.into())]);
    let wifi_settings = ["/settings/2", "/settings/3", "/settings/4", "/settings/5"];
    mock.object(wlan, NM_DEVICE, &device("wlan0", 2, 30, 3, &wifi_settings));
    mock.object(
        wlan,
        NM_WIRELESS,
        &[
            ("LastScan", (-1i64).into()),
            ("WirelessCapabilities", 63u32.into()),
            ("ActiveAccessPoint", object("/").into()),
            ("Mode", 2u32.into()),
        ],
    );
    mock.object(other, NM_DEVICE, &device("tun0", 16, 100, 3, &[]));
    mock.object("/ap/1", NM_AP, &access_point("Home", 40, 1, 0x188));
    mock.object("/ap/2", NM_AP, &access_point("Home", 80, 1, 0x588));
    mock.object("/ap/3", NM_AP, &access_point("Cafe", 55, 0, 0));
    mock.object("/ap/4", NM_AP, &access_point("Neighbour", 20, 1, 0x188));
    let mut hotspot = profile("Hotspot", "Mine", 5, &psk("wpa-psk"));
    hotspot.get_mut("802-11-wireless").unwrap().insert("mode".into(), "ap".into());
    let settings = std::sync::Arc::new(std::sync::Mutex::new(BTreeMap::from([
        ("/settings/1".to_owned(), profile("Wire", "", 10, &[])),
        ("/settings/2".to_owned(), profile("Home old", "Home", 10, &psk("wpa-psk"))),
        ("/settings/3".to_owned(), profile("Home new", "Home", 20, &psk("sae"))),
        ("/settings/4".to_owned(), profile("Away", "Far away", 0, &psk("wpa-eap"))),
        ("/settings/5".to_owned(), hotspot),
        ("/settings/6".to_owned(), profile("Neighbour", "Neighbour", 0, &psk("wpa-psk"))),
    ])));
    for path in settings.lock().unwrap().keys() {
        mock.object(path, NM_SETTINGS, &[]);
    }
    let known = settings.clone();
    mock.method(NM_SETTINGS, "GetSettings", move |path, _| Ok((known.lock().unwrap()[path].clone(),)));
    mock.accepts(NM_SETTINGS, &["Update", "Delete", "ClearSecrets"]);
    let devices = [eth, wlan, other].map(object).to_vec();
    mock.method(NM, "GetAllDevices", move |_, _| Ok((devices.clone(),)));
    mock.method(NM, "ActivateConnection", |_, _| Ok((ObjectPath::from_static("/active/1"),)));
    mock.method(NM, "AddAndActivateConnection", |_, _| {
        Ok((ObjectPath::from_static("/settings/6"), ObjectPath::from_static("/active/1")))
    });
    mock.method(NM, "CheckConnectivity", |_, _| Ok((4u32,)));
    mock.accepts(NM_DEVICE, &["Disconnect"]);
    let access_points = ["/ap/1", "/ap/2", "/ap/3"].map(object).to_vec();
    mock.method(NM_WIRELESS, "GetAllAccessPoints", move |_, _| Ok((access_points.clone(),)));
    mock.accepts(NM_WIRELESS, &["RequestScan"]);
    let mock = mock.start();

    let mut shell = start(bus);
    let mut t = Transcript { shell: &mut *shell, text: String::new() };
    t.step("start", &[], || {});
    mock.take_calls();
    for command in [
        "Networking.checkConnectivity()",
        "Networking.connectivityCheckEnabled = true",
        "Networking.checkConnectivity()",
        "Networking.wifiEnabled = false",
        "device('wlan0').autoconnect = false",
        "device('wlan0').nmManaged = false",
        "device('wlan0').disconnect()",
        "device('wlan0').scannerEnabled = true",
        "network('eth0').connect()",
        "network('eth0').disconnect()",
        "network('Cafe').connect()",
        "network('Cafe').connectWithPsk('secret')",
        "network('Home').connect()",
        "network('Home').connectWithSettings(profile('Home old'))",
        "network('Home').connectWithPsk('secret')",
        "network('Far away').connect()",
        "network('Home').forget()",
        "profile('Away').clearSecrets()",
        "profile('Away').forget()",
        "profile('Home old').write(changes)",
    ] {
        t.run(command, &[&mock]);
        // In no order in the C++ runtime.
        let deleted = |a, b| format!("> /settings/{a} Delete()\n> /settings/{b} Delete()\n");
        t.text = t.text.replace(&deleted(3, 2), &deleted(2, 3));
    }
    let set = |path: &str, interface: &'static str, changes: &[(&str, Value)]| mock.set(path, interface, changes);
    t.step("an access point appears", &[], || {
        mock.emit(wlan, NM_WIRELESS, "AccessPointAdded", &(object("/ap/4"),));
    });
    t.run("network('Neighbour').connectWithPsk('secret')", &[&mock]);
    t.step("connectivity", &[], || set(NM_PATH, NM, &[("Connectivity", 4u32.into())]));
    t.step("it connects", &[], || {
        let active = [("Connection", object("/settings/6").into()), ("State", 1u32.into())];
        mock.object("/active/1", NM_ACTIVE, &active);
        let changes = [
            ("State", 50u32.into()),
            ("AvailableConnections", paths(&[&wifi_settings[..], &["/settings/6"]].concat())),
            ("ActiveConnection", object("/active/1").into()),
        ];
        set(wlan, NM_DEVICE, &changes);
    });
    t.step("with a wrong password", &[], || {
        mock.emit(wlan, NM_DEVICE, "StateChanged", &(120u32, 60u32, 7u32));
        set("/active/1", NM_ACTIVE, &[("State", 4u32.into())]);
        mock.emit("/active/1", NM_ACTIVE, "StateChanged", &(4u32, 3u32));
    });
    t.step("and is forgotten", &[], || {
        let changes = [("AvailableConnections", paths(&wifi_settings)), ("ActiveConnection", object("/").into())];
        set(wlan, NM_DEVICE, &[&changes[..], &[("State", 30u32.into())]].concat());
    });
    t.step("connected", &[], || {
        let active = [("Connection", object("/settings/2").into()), ("State", 2u32.into())];
        mock.object("/active/2", NM_ACTIVE, &active);
        set(wlan, NM_WIRELESS, &[("ActiveAccessPoint", object("/ap/1").into())]);
        set(wlan, NM_DEVICE, &[("ActiveConnection", object("/active/2").into()), ("State", 100u32.into())]);
        // The C++ runtime only looks for the access point in use when a signal changes.
        set("/ap/1", NM_AP, &[("Strength", 41u8.into())]);
    });
    mock.take_calls();
    t.run("network('Home').connect()", &[&mock]);
    t.run("network('Home').disconnect()", &[&mock]);
    t.step("a weaker signal", &[], || set("/ap/1", NM_AP, &[("Strength", 33u8.into())]));
    t.run("device('wlan0').scannerEnabled = false", &[&mock]);
    t.step("a renamed profile", &[], || {
        settings.lock().unwrap().insert("/settings/2".into(), profile("Renamed", "Home", 30, &psk("wpa-psk")));
        mock.emit("/settings/2", NM_SETTINGS, "Updated", &());
    });
    t.step("access points disappear", &[], || {
        for path in ["/ap/1", "/ap/2", "/ap/3", "/ap/9"] {
            mock.emit(wlan, NM_WIRELESS, "AccessPointRemoved", &(object(path),));
        }
    });
    t.step("no cable", &[], || {
        set(eth, NM_DEVICE, &[("InterfaceFlags", 3u32.into()), ("State", 20u32.into())]);
        set(eth, NM_WIRED, &[("Speed", 0u32.into())]);
    });
    t.step("all states", &[], || set(eth, NM_DEVICE, &[("State", 115u32.into())]));
    t.step("states that aren't", &[], || {
        set(eth, NM_DEVICE, &[("State", 35u32.into())]);
        set(wlan, NM_WIRELESS, &[("Mode", 9u32.into())]);
    });
    t.step("a device is gone", &[], || {
        mock.emit(NM_PATH, NM, "DeviceRemoved", &(object(eth),));
        mock.emit(NM_PATH, NM, "DeviceRemoved", &(object(other),));
    });
    t.step("and there again", &[], || mock.emit(NM_PATH, NM, "DeviceAdded", &(object(eth),)));
    // Whether there is a second one depends on how long this takes.
    let (first, rest) = t.text.split_once(SCAN).unwrap();
    format!("{first}{SCAN}{}", rest.replace(SCAN, ""))
}

scenario!(
    network,
    network_cpp,
    NetworkShell::start,
    |bus| {
        let changes = r#"
            property var changes: ({
                connection: { id: "Renamed", autoconnect: false },
                "802-11-wireless": { ssid: "Home", mtu: 9 },
                "802-11-wireless-security": { "key-mgmt": null },
                ipv4: { dns: [1, 2], addresses: "wrong", "dns-search": ["example.org"] },
                ipv6: { addresses: [["a", 64, "b"]] }
            })"#;
        CppShell::start(bus, "import Quickshell.Networking", &format!("{changes}{NETWORK_QML}"))
    },
    network_scenario
);

/// The C++ runtime has no network until it is started again.
#[test]
fn networkmanager_may_come_and_go() {
    let Some(bus) = TestBus::new() else { return };
    let mut shell = NetworkShell::start(&bus);
    assert!(settled(&mut shell).starts_with("None|false"));
    let mock = Mock::new(&bus, "");
    mock.object(NM_PATH, NM, &[("WirelessEnabled", true.into())]);
    mock.object("/device/1", NM_DEVICE, &[("DeviceType", 1u32.into()), ("InterfaceFlags", 0x10000u32.into())]);
    mock.object("/device/1", NM_WIRED, &[("Speed", 100u32.into())]);
    mock.method(NM, "GetAllDevices", |_, _| Ok((vec![ObjectPath::from_static("/device/1")],)));
    let mock = mock.start();
    for _ in 0..2 {
        mock.own(NM);
        let text = settled(&mut shell);
        assert!(text.starts_with("NetworkManager|true") && text.contains("Wired|") && text.contains("\n-|"), "{text}");
        mock.disown(NM);
        assert_eq!(settled(&mut shell).lines().count(), 1);
    }
}

const POLKIT: &str = "org.freedesktop.PolicyKit1";
const AUTHORITY_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const AUTHORITY: &str = "org.freedesktop.PolicyKit1.Authority";
const POLKIT_AGENT: &str = "org.freedesktop.PolicyKit1.AuthenticationAgent";
const AGENT_PATH: &str = "/org/example/Agent";

struct PolkitShell {
    agent: PolkitAgent,
    registered: bool,
    request: Option<AuthRequest>,
    flow: AuthFlow,
    log: Vec<String>,
}

const POLKIT_QML: &str = r#"
    property var log: []
    readonly property var flow: agent.flow
    PolkitAgent {
        id: agent
        path: "/org/example/Agent"
        onAuthenticationRequestStarted: {
            root.log.push("started");
            flow.authenticationSucceeded.connect(() => root.log.push("succeeded"));
            flow.authenticationFailed.connect(() => root.log.push("failed"));
            flow.authenticationRequestCancelled.connect(() => root.log.push("cancelled"));
        }
    }
    function showIdentity(i) { return [i.id, i.string, i.displayName, i.isGroup].join(); }
    function dump() {
        const f = agent.flow;
        const lines = [[agent.isRegistered, agent.isActive].join("|"), root.log.join()];
        if (f) lines.push([f.message, f.iconName, f.actionId, f.cookie].join("|"),
            f.identities.map(showIdentity).join("|"),
            [f.identities.indexOf(f.selectedIdentity), f.isResponseRequired, f.inputPrompt, f.responseVisible,
                f.supplementaryMessage, f.supplementaryIsError, f.isCompleted, f.isSuccessful, f.isCancelled,
                f.failed].join("|"));
        return lines.join("\n");
    }
"#;

fn polkit_helper() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/polkit-helper.sh")
}

/// The golden calls uid 0 `root`; Fedora's passwd calls it `Super User`.
fn display_name(identity: &Identity) -> &str {
    if identity.display_name == "Super User" { "root" } else { &identity.display_name }
}

impl PolkitShell {
    fn start(bus: &TestBus) -> Self {
        Self::with_helper(bus, polkit_helper())
    }

    fn with_helper(bus: &TestBus, program: std::path::PathBuf) -> Self {
        let helper = HelperPaths { socket: "/nowhere".into(), programs: vec!["/nowhere".into(), program] };
        let env = bus.env.with("LANG", "C.UTF-8");
        let agent = PolkitAgent::start(&env, &logger().0, AGENT_PATH, helper, noop_waker());
        Self { agent, registered: false, request: None, flow: AuthFlow::default(), log: Vec::new() }
    }
}

impl Shell for PolkitShell {
    fn dump(&mut self) -> String {
        for event in self.agent.drain() {
            match event {
                PolkitEvent::RegisteredChanged(registered) => self.registered = registered,
                PolkitEvent::RequestStarted(request) => {
                    assert!(self.request.replace(request).is_none());
                    self.flow = AuthFlow::default();
                    self.log.push("started".into());
                }
                PolkitEvent::FlowChanged(change) => self.flow.apply(change),
                PolkitEvent::AuthenticationSucceeded => self.log.push("succeeded".into()),
                PolkitEvent::AuthenticationFailed => self.log.push("failed".into()),
                PolkitEvent::RequestCancelled => self.log.push("cancelled".into()),
                PolkitEvent::RequestFinished => {
                    assert!(self.flow.is_completed);
                    self.request = None;
                }
            }
        }
        let mut lines = vec![format!("{}|{}", self.registered, self.request.is_some()), self.log.join(",")];
        if let Some(r) = &self.request {
            let f = &self.flow;
            let identities =
                r.identities.iter().map(|i| format!("{},{},{},{}", i.id, i.name, display_name(i), i.is_group));
            lines.push(format!("{}|{}|{}|{}", r.message, r.icon_name, r.action_id, r.cookie));
            lines.push(identities.collect::<Vec<_>>().join("|"));
            lines.push(format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                f.selected_identity,
                f.is_response_required,
                f.input_prompt,
                f.response_visible,
                f.supplementary_message,
                f.supplementary_is_error,
                f.is_completed,
                f.is_successful,
                f.is_cancelled,
                f.failed
            ));
        }
        lines.join("\n")
    }

    fn run(&mut self, command: &str) {
        let cookie = self.request.as_ref().map(|request| request.cookie.clone()).unwrap_or_default();
        match command.split('"').collect::<Vec<_>>()[..] {
            ["flow.submit(", response, ")"] => self.agent.submit(&cookie, response),
            ["flow.cancelAuthenticationRequest()"] => self.agent.cancel(&cookie),
            ["select", index] => self.agent.select_identity(&cookie, index.parse().unwrap()),
            _ => panic!("{command}"),
        }
    }
}

fn polkit_mock(bus: &TestBus) -> Mock {
    let mock = Mock::new(bus, "");
    let properties = [("BackendName", "js".into()), ("BackendVersion", "124".into()), ("BackendFeatures", 1u32.into())];
    mock.object(AUTHORITY_PATH, AUTHORITY, &properties);
    mock.accepts(AUTHORITY, &["RegisterAuthenticationAgent", "UnregisterAuthenticationAgent"]);
    mock.own("org.freedesktop.login1");
    mock.object("/org/freedesktop/login1", "org.freedesktop.login1.Manager", &[]);
    mock.object("/session", "org.freedesktop.login1.Session", &[("Id", "c2".into())]);
    mock.method("org.freedesktop.login1.Manager", "GetSessionByPID", |_, _| Ok((ObjectPath::from_static("/session"),)));
    mock.own(POLKIT);
    mock.start()
}

type Details = HashMap<&'static str, Value>;
type Offered = (&'static str, &'static str, u32);

/// Asks an agent as polkit does.
fn authenticate(mock: &Mock, agent: &str, cookie: &str, identities: &[Offered]) {
    let identities: Vec<(String, Details)> = identities
        .iter()
        .map(|(kind, key, id)| {
            (kind.to_string(), HashMap::from([(*key, if *key == "name" { "x".into() } else { (*id).into() })]))
        })
        .collect();
    let details = HashMap::from([("polkit.message", "x")]);
    let body = ("org.example.act", "Allow it?", "dialog-password", details, cookie.to_owned(), identities);
    mock.ask(agent, AGENT_PATH, POLKIT_AGENT, "BeginAuthentication", cookie, body);
}

/// Without those of logind, which the C++ runtime reads from files.
fn polkit_calls(mock: &Mock) -> String {
    let calls = mock.take_calls().into_iter().filter(|call| !call.starts_with("/org/freedesktop/login1"));
    calls.map(|call| format!("> {call}\n")).collect()
}

fn polkit_scenario(bus: &TestBus, start: Start) -> String {
    let mock = polkit_mock(bus);
    let mut shell = start(bus);
    let mut t = Transcript { shell: &mut *shell, text: String::new() };
    t.step("start", &[], || {});
    t.text += &polkit_calls(&mock);
    let agent = mock.caller();
    let (root, nobody) = (("unix-user", "uid", 0), ("unix-user", "uid", 123_456_789));
    let ask = |cookie: &str, identities: &[Offered]| authenticate(&mock, &agent, cookie, identities);
    t.step("a request", &[], || ask("one", &[root, nobody, ("unix-group", "gid", 0), root]));
    for response in ["me", "wrong", "me", "right"] {
        t.run(&format!("flow.submit(\"{response}\")"), &[&mock]);
    }
    t.step("a request to cancel", &[&mock], || ask("two", &[root]));
    t.run("flow.cancelAuthenticationRequest()", &[&mock]);
    t.step("a request that polkit cancels", &[&mock], || ask("three", &[root]));
    let cancel = |cookie: &str| {
        mock.ask(&agent, AGENT_PATH, POLKIT_AGENT, "CancelAuthentication", "cancel", (cookie.to_owned(),));
    };
    t.step("cancelled", &[&mock], || cancel("three"));
    t.step("again", &[&mock], || cancel("three"));
    t.step("nobody could", &[&mock], || ask("four", &[("unix-netgroup", "name", 1)]));
    t.text
}

scenario!(
    polkit,
    polkit_cpp,
    PolkitShell::start,
    |bus| {
        // A library to preload that has libpolkit run our helper, and never the real one.
        let library = std::env::var("DUX_POLKIT_SHIM").expect("DUX_POLKIT_SHIM names the library");
        let helper = polkit_helper();
        let env = [("LD_PRELOAD", &*library), ("DUX_POLKIT_HELPER", helper.to_str().unwrap()), ("LANG", "C.UTF-8")];
        CppShell::start_with(bus, "import Quickshell.Services.Polkit", POLKIT_QML, &env)
    },
    polkit_scenario
);

/// What the C++ runtime does otherwise: it drops a request when the next one comes, and says that one failed when
/// another identity is selected.
#[test]
fn polkit_requests_wait_in_line() {
    let Some(bus) = TestBus::new() else { return };
    let mock = polkit_mock(&bus);
    let mut shell = PolkitShell::start(&bus);
    assert_eq!(settled(&mut shell), "true|false\n");
    let agent = mock.caller();
    mock.take_calls();
    let (root, daemon, group) = (("unix-user", "uid", 0), ("unix-user", "uid", 1), ("unix-group", "gid", 0));
    authenticate(&mock, &agent, "one", &[root, group, daemon]);
    let dump = settled(&mut shell);
    assert!(dump.contains("Hello root,\nwith one|false") && dump.contains("Name: |true"), "{dump}");
    authenticate(&mock, &agent, "two", &[root]);
    settled(&mut shell);
    authenticate(&mock, &agent, "three", &[root]);
    let cancel = ("two".to_owned(),);
    settled(&mut shell);
    mock.ask(&agent, AGENT_PATH, POLKIT_AGENT, "CancelAuthentication", "cancel", cancel);
    shell.run("select\"2");
    let dump = settled(&mut shell);
    assert!(dump.contains("\nstarted\n") && dump.contains("with one|false|false|false|false|false"), "{dump}");
    assert!(!dump.contains("Hello root"), "{dump}");
    // The helper can't do anything for groups.
    shell.run("select\"1");
    assert!(settled(&mut shell).contains("\n1|false||false"));
    shell.run("flow.cancelAuthenticationRequest()");
    let dump = settled(&mut shell);
    assert!(dump.contains("started,failed,started") && dump.contains("with three"), "{dump}");
    let calls = mock.take_calls().join("\n");
    assert!(
        calls.contains("two: org.freedesktop.PolicyKit1.Error.Cancelled") && calls.contains("cancel: done"),
        "{calls}"
    );

    // Nobody else may ask, and polkit has to be told again when it was started again.
    let other = Mock::new(&bus, "").start();
    authenticate(&other, &agent, "four", &[root]);
    settled(&mut shell);
    assert!(other.take_calls()[0].contains("AccessDenied"));
    mock.disown(POLKIT);
    let dump = settled(&mut shell);
    assert!(dump.starts_with("false|false") && dump.ends_with("cancelled"), "{dump}");
    mock.own(POLKIT);
    assert!(settled(&mut shell).starts_with("true|false"));
}

#[test]
fn a_broken_polkit_helper_releases_the_request_and_the_queue() {
    let Some(bus) = TestBus::new() else { return };
    let mock = polkit_mock(&bus);
    let mut shell = PolkitShell::with_helper(&bus, "/bin/false".into());
    until(&mut shell, |dump| dump.starts_with("true"));
    let agent = mock.caller();
    for cookie in ["one", "two"] {
        authenticate(&mock, &agent, cookie, &[("unix-user", "uid", 0)]);
    }
    until(&mut shell, |dump| dump == "true|false\nstarted,started");
    assert_eq!(settled(&mut shell), "true|false\nstarted,started");
    let calls = mock.take_calls().join("\n");
    for cookie in ["one", "two"] {
        assert!(calls.contains(&format!("{cookie}: org.freedesktop.PolicyKit1.Error.Cancelled")), "{calls}");
    }
}

/// A peer can relinquish its name without disconnecting. Its old enumeration
/// is not the replacement's list, even if the answer eventually arrives.
#[test]
fn upower_replaced_during_enumeration() {
    use std::sync::{Mutex, mpsc};
    let Some(bus) = TestBus::new() else { return };
    let old = Mock::new(&bus, UPOWER);
    old.object(UPOWER_PATH, UPOWER, &[("OnBattery", "wrong type".into())]);
    old.method(UPOWER, "GetDisplayDevice", |_, _| Ok((false,)));
    let (sent, waiting) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let gate = Mutex::new(gate);
    old.method(UPOWER, "EnumerateDevices", move |_, _| {
        sent.send(()).unwrap();
        _ = gate.lock().unwrap().recv();
        Ok((paths(&["/d/retired"]),))
    });
    let old = old.start();
    // Goes before the service does, whose thread waits for it.
    let release = release;
    let mut shell = UPowerShell::start(&bus);
    waiting.recv().unwrap();
    old.disown(UPOWER);
    let new = Mock::new(&bus, UPOWER);
    new.object(UPOWER_PATH, UPOWER, &[("OnBattery", true.into())]);
    for name in ["/d/retired", "/d/current"] {
        new.object(name, UPOWER_DEVICE, &device(2, name));
    }
    new.method(UPOWER, "GetDisplayDevice", |_, _| Ok((ObjectPath::from_static("/d/current"),)));
    new.method(UPOWER, "EnumerateDevices", |_, _| Ok((paths(&["/d/current"]),)));
    let new = new.start();
    until(&mut shell, |dump| dump.starts_with("true") && dump.contains("/d/current"));
    release.send(()).unwrap();
    // It answers one after the other, and the bus keeps the order: what the new one says next comes after that.
    let get = ("org.freedesktop.UPower", "OnBattery");
    let old = old.unique_name();
    let asks = bus.connect();
    _ = asks.call::<_, ()>(Some(&old), UPOWER_PATH, Some("org.freedesktop.DBus.Properties"), "Get", &get, TIMEOUT);
    new.set(UPOWER_PATH, UPOWER, &[("OnBattery", false.into())]);
    until(&mut shell, |dump| dump.starts_with("false"));
    let after = settled(&mut shell);
    assert!(!after.contains("/d/retired"), "{after}");
    assert_eq!(shell.devices.len(), 1);
}

/// A connection that owns the names but never pumps calls. Each service
/// must discover the next owner, including after an unusable reply.
#[test]
fn silent_peers_do_not_pin_their_models() {
    let Some(bus) = TestBus::new() else { return };
    const MUSIC: &str = "org.mpris.MediaPlayer2.test";
    let silent = Mock::new(&bus, "");
    for name in [MUSIC, BLUEZ, NM, POLKIT, UPOWER] {
        silent.own(name);
    }
    let mut music = MprisShell::start(&bus);
    let mut blue = BluetoothShell::start(&bus);
    let mut network = NetworkShell::start(&bus);
    let mut power = UPowerShell::start(&bus);
    let mut agent = PolkitShell::start(&bus);
    let mut notifications = NotificationShell::start(&bus);
    let sender = application(&bus);
    sender.notify(None, "while waiting", &[], &[]);
    drop(sender);
    assert!(settled(&mut notifications).contains("while waiting"));
    drop(silent);
    let broken = Mock::new(&bus, "");

    broken.object("/", OBJECT_MANAGER, &[]).method(OBJECT_MANAGER, "GetManagedObjects", |_, _| Ok((false,)));
    broken.object(NM_PATH, NM, &[("WirelessEnabled", "yes".into())]).method(NM, "GetAllDevices", |_, _| Ok((false,)));
    broken.object(MPRIS_PATH, APP, &[("Identity", 2u32.into())]);
    broken.object(MPRIS_PATH, PLAYER, &[("CanPlay", "yes".into())]);
    let broken = broken.start();
    for name in [BLUEZ, NM, MUSIC] {
        broken.own(name);
    }
    settled(&mut network);
    assert!(network.devices.is_empty());
    assert!(broken.take_calls().iter().any(|c| c.contains("GetManagedObjects")));
    drop(broken);
    for round in 1..=2 {
        let mock = Mock::new(&bus, "");

        let label = format!("radio{round}");
        let props = [("Alias", Value::from(label.as_str())), ("Powered", true.into())];
        let path = "/org/bluez/hci0";
        let objects: Objects =
            [(ObjectPath::from_static(path), [interface(ADAPTER, &props)].into_iter().collect())].into_iter().collect();
        mock.object(path, ADAPTER, &props);
        mock.object("/", OBJECT_MANAGER, &[])
            .method(OBJECT_MANAGER, "GetManagedObjects", move |_, _| Ok((objects.clone(),)));
        mock.object(NM_PATH, NM, &[("WirelessEnabled", true.into())])
            .method(NM, "GetAllDevices", |_, _| Ok((paths(&[]),)));
        mock.object(MPRIS_PATH, APP, &[("Identity", label.as_str().into())]);
        mock.object(MPRIS_PATH, PLAYER, &[("CanControl", true.into()), ("Metadata", dict(&[]))]);
        mock.object(UPOWER_PATH, UPOWER, &[("OnBattery", true.into())]);
        mock.object("/d/line", UPOWER_DEVICE, &device(1, &label));
        mock.method(UPOWER, "GetDisplayDevice", |_, _| Ok((ObjectPath::from_static("/d/line"),)));
        mock.method(UPOWER, "EnumerateDevices", |_, _| Ok((paths(&["/d/line"]),)));
        let mock = mock.start();
        for name in [BLUEZ, NM, MUSIC, UPOWER] {
            mock.own(name);
        }
        let authority = polkit_mock(&bus);
        assert!(settled(&mut agent).starts_with("true|false"));
        assert!(music.dump().contains(&label));
        assert!(blue.dump().contains(&label));
        assert!(power.dump().contains(&label));
        assert!(network.dump().starts_with("NetworkManager|true"));
        drop((mock, authority));
        assert!(settled(&mut agent).starts_with("false|false"));
        music.dump();
        blue.dump();
        power.dump();
        assert!(network.dump().starts_with("None|false"));
        assert!(music.players.is_empty() && blue.adapters.is_empty() && power.devices.is_empty());
    }
}

#[test]
fn replacing_a_tray_peer_while_its_menu_is_open() {
    let Some(bus) = TestBus::new() else { return };
    let mut shell = TrayShell::start(&bus);
    let registrar = Mock::new(&bus, "").start();
    let register =
        || registrar.call(WATCHER, "/StatusNotifierWatcher", "RegisterStatusNotifierItem", "org.example.TrayTest");
    let silent = Mock::new(&bus, "");
    silent.own("org.example.TrayTest");
    register();
    settled(&mut shell);
    drop(silent);
    for broken in [true, false, false] {
        let mock = Mock::new(&bus, "org.example.TrayTest");
        mock.object(
            ITEM_PATH,
            ITEM,
            &[
                ("Id", "one".into()),
                ("Status", "Active".into()),
                ("Title", "Menu".into()),
                ("Category", "Communications".into()),
                ("IconName", "mail".into()),
                ("Menu", ObjectPath::from_static("/Menu").into()),
            ],
        );
        mock.object("/Menu", MENU, &[]);
        mock.method(MENU, "AboutToShow", |_, _| Ok((false,)));
        mock.raw_method(MENU, "GetLayout", move |_, _| {
            let layout = if broken { false.into() } else { menu_layout(false) };
            Ok(common::dbus::encode_values(&[1u32.into(), layout]))
        });
        let mock = mock.start();
        register();
        assert!(settled(&mut shell).contains("one|Menu"));
        shell.run("open('one')");
        settled(&mut shell);
        assert!(mock.take_calls().iter().any(|c| c.contains("GetLayout")));
        if !broken {
            assert!(shell.menus.values().any(|m| m.contains_key(&0)));
        }
        drop(mock);
        assert_eq!(settled(&mut shell), "");
        assert!(shell.items.is_empty() && shell.menus.is_empty());
    }
}

#[test]
fn the_first_player_snapshot_includes_position() {
    let Some(bus) = TestBus::new() else { return };
    let mock = Mock::new(&bus, "org.mpris.MediaPlayer2.clock");
    mock.object(MPRIS_PATH, APP, &[("Identity", "Clock".into())]);
    mock.object(
        MPRIS_PATH,
        PLAYER,
        &[("Metadata", track("first")), ("PlaybackStatus", "Paused".into()), ("Position", 5_500_000i64.into())],
    );
    let mock = mock.start();
    let mut shell = MprisShell::start(&bus);
    until(&mut shell, |text| text.contains("Clock"));
    settled(&mut shell);
    assert!(mock.gets().is_empty());
    mock.set(MPRIS_PATH, PLAYER, &[("Metadata", track("second"))]);
    until(&mut shell, |text| text.contains("second"));
    settled(&mut shell);
    assert_eq!(mock.gets(), ["Position"]);
}
