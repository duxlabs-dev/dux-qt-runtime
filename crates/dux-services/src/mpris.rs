//! Media players, by MPRIS.
//!
//! Ported from src/services/mpris/{watcher,player}.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use rune_dbus::EncodeBody;

use crate::dbus::{
    Bus, BusKind, ObjectPath, Prop, Props, PropsEvent, Remote, SignalRule, State, Target, Value, error_text, optional,
    required, spawn,
};
use crate::env::Env;
use crate::log;
use crate::log::{Category, DEFAULT, Level, Logger};
use crate::service::{EventSender, Waker, channel, named_enum, observed};
use crate::variant::{Variant, VariantMap};

const WATCHER: Category = Category::new("quickshell.service.mpris.watcher", Level::Warning);
const PLAYER: Category = Category::new("quickshell.service.mp.player", Level::Warning);

const NAMESPACE: &str = "org.mpris.MediaPlayer2";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER_INTERFACE: &str = "org.mpris.MediaPlayer2.Player";

named_enum! {
    pub enum PlaybackState: u8 {
        Stopped = 0 => "Stopped",
        Playing = 1 => "Playing",
        Paused = 2 => "Paused",
    }
}

named_enum! {
    pub enum LoopState: u8 {
        None = 0 => "None",
        Track = 1 => "Track",
        Playlist = 2 => "Playlist",
    }
}

/// Where in the track the player was at some time. Players don't tell while they play, so it is worked out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    /// In microseconds.
    base: i64,
    at: Option<Instant>,
    rate: f64,
    state: PlaybackState,
}

impl Position {
    /// Whether the player tells it at all.
    pub fn is_supported(&self) -> bool {
        self.at.is_some()
    }

    /// In seconds.
    pub fn seconds(&self, now: Instant) -> f64 {
        self.milliseconds(now) as f64 / 1000.0
    }

    fn milliseconds(&self, now: Instant) -> i64 {
        let Some(at) = self.at else { return 0 };
        let passed = match self.state {
            PlaybackState::Stopped => return 0,
            PlaybackState::Paused => 0.0,
            PlaybackState::Playing => now.saturating_duration_since(at).as_millis() as f64 * self.rate,
        };
        (self.base / 1000).saturating_add(passed as i64)
    }
}

observed! {
    pub struct Player / PlayerChange {
        can_control / CanControl: bool = false,
        can_play / CanPlay: bool = false,
        can_pause / CanPause: bool = false,
        can_toggle_playing / CanTogglePlaying: bool = false,
        can_seek / CanSeek: bool = false,
        can_go_next / CanGoNext: bool = false,
        can_go_previous / CanGoPrevious: bool = false,
        can_quit / CanQuit: bool = false,
        can_raise / CanRaise: bool = false,
        can_set_fullscreen / CanSetFullscreen: bool = false,
        /// The name to show.
        identity / Identity: String = String::new(),
        /// The id of its desktop entry, or empty.
        desktop_entry / DesktopEntry: String = String::new(),
        position / Position: Position =
            Position { base: 0, at: None, rate: 1.0, state: PlaybackState::Stopped },
        /// In seconds. None if the player doesn't tell; it is then taken to be as long as the position.
        length / Length: Option<f64> = None,
        volume / Volume: f64 = 1.0,
        volume_supported / VolumeSupported: bool = false,
        /// Counts the tracks.
        unique_id / UniqueId: u32 = 0,
        metadata / Metadata: VariantMap = VariantMap::new(),
        track_title / TrackTitle: String = String::new(),
        track_artist / TrackArtist: String = String::new(),
        track_album / TrackAlbum: String = String::new(),
        track_album_artist / TrackAlbumArtist: String = String::new(),
        track_art_url / TrackArtUrl: String = String::new(),
        playback_state / PlaybackState: PlaybackState = PlaybackState::Stopped,
        is_playing / IsPlaying: bool = false,
        loop_state / LoopState: LoopState = LoopState::None,
        loop_supported / LoopSupported: bool = false,
        rate / Rate: f64 = 1.0,
        min_rate / MinRate: f64 = 1.0,
        max_rate / MaxRate: f64 = 1.0,
        shuffle / Shuffle: bool = false,
        shuffle_supported / ShuffleSupported: bool = false,
        fullscreen / Fullscreen: bool = false,
        supported_uri_schemes / SupportedUriSchemes: Vec<String> = Vec::new(),
        supported_mime_types / SupportedMimeTypes: Vec<String> = Vec::new(),
    }
}

/// Players go by their name on the bus.
#[derive(Clone, Debug, PartialEq)]
pub enum MprisEvent {
    PlayerAdded(String, Box<Player>),
    PlayerRemoved(String),
    /// Another track is about to play. The changes to its metadata follow, and then `PostTrackChanged`.
    TrackChanged(String),
    PlayerChanged(String, PlayerChange),
    PostTrackChanged(String),
}

/// The service, until dropped.
pub struct Mpris {
    remote: Remote<Service>,
    events: Receiver<MprisEvent>,
}

impl Mpris {
    pub fn start(env: &Env, logger: &Logger, waker: Waker) -> Self {
        let (sender, events) = channel(waker);
        let remote = spawn(
            "dux-mpris",
            BusKind::Session,
            env,
            logger,
            |bus| Service::new(bus, sender),
            |logger| {
                log!(logger, WATCHER, Warning, "Could not connect to DBus. Mpris service will not work.");
            },
        );
        Self { remote, events }
    }

    pub fn drain(&self) -> impl Iterator<Item = MprisEvent> {
        self.events.try_iter()
    }

    fn with(&self, player: &str, command: impl FnOnce(&mut Entry, &mut Bus<Service>) + Send + 'static) {
        let player = player.to_owned();
        self.remote.run(move |state, bus| {
            if let Some(entry) = state.players.get_mut(&player) {
                command(entry, bus);
            }
        });
    }

    /// Calls a method if the player says that it can.
    fn request(&self, player: &str, allowed: fn(&Player) -> bool, needs: &'static str, method: &'static str) {
        self.with(player, move |entry, bus| {
            if entry.allow(bus, allowed, needs, method) {
                entry.call_player(bus, method, &());
            }
        });
    }

    pub fn raise(&self, player: &str) {
        self.with(player, |entry, bus| {
            if entry.allow(bus, |p| p.can_raise, "canRaise", "raise") {
                entry.call(bus, &entry.app.target, "Raise", &());
            }
        });
    }

    pub fn quit(&self, player: &str) {
        self.with(player, |entry, bus| {
            if entry.allow(bus, |p| p.can_quit, "canQuit", "quit") {
                entry.call(bus, &entry.app.target, "Quit", &());
            }
        });
    }

    pub fn open_uri(&self, player: &str, uri: &str) {
        let uri = uri.to_owned();
        self.with(player, move |entry, bus| entry.call_player(bus, "OpenUri", &(uri,)));
    }

    pub fn next(&self, player: &str) {
        self.request(player, |p| p.can_go_next, "canGoNext", "Next");
    }

    pub fn previous(&self, player: &str) {
        self.request(player, |p| p.can_go_previous, "canGoPrevious", "Previous");
    }

    /// Moves by an offset in seconds.
    pub fn seek(&self, player: &str, offset: f64) {
        self.with(player, move |entry, bus| {
            if entry.allow(bus, |p| p.can_seek, "canSeek", "seek") {
                entry.call_player(bus, "Seek", &(microseconds(offset),));
            }
        });
    }

    /// In seconds.
    pub fn set_position(&self, player: &str, position: f64) {
        self.with(player, move |entry, bus| entry.set_position(bus, position));
    }

    pub fn set_volume(&self, player: &str, volume: f64) {
        self.with(player, move |entry, bus| {
            if entry.allow(bus, |p| p.can_control, "canControl", "set volume")
                && entry.allow(bus, |p| p.volume_supported, "volumeSupported", "set volume")
            {
                entry.set(bus, "Volume", volume.into());
            }
        });
    }

    pub fn set_playback_state(&self, player: &str, state: PlaybackState) {
        self.with(player, move |entry, bus| entry.set_playback_state(bus, state));
    }

    pub fn play(&self, player: &str) {
        self.set_playback_state(player, PlaybackState::Playing);
    }

    pub fn pause(&self, player: &str) {
        self.set_playback_state(player, PlaybackState::Paused);
    }

    pub fn stop(&self, player: &str) {
        self.set_playback_state(player, PlaybackState::Stopped);
    }

    pub fn toggle_playing(&self, player: &str) {
        self.with(player, |entry, bus| {
            let playing = entry.known.is_playing;
            entry.set_playback_state(bus, if playing { PlaybackState::Paused } else { PlaybackState::Playing });
        });
    }

    pub fn set_loop_state(&self, player: &str, state: LoopState) {
        self.with(player, move |entry, bus| {
            if entry.allow(bus, |p| p.can_control, "canControl", "set loopState")
                && entry.allow(bus, |p| p.loop_supported, "loopSupported", "set loopState")
                && entry.known.loop_state != state
            {
                entry.set(bus, "LoopStatus", state.name().into());
            }
        });
    }

    pub fn set_rate(&self, player: &str, rate: f64) {
        self.with(player, move |entry, bus| {
            let (min, max) = (entry.known.min_rate, entry.known.max_rate);
            if rate < min || rate > max || rate.is_nan() {
                let name = &entry.player.target.service;
                log!(
                    bus.logger,
                    DEFAULT,
                    Warning,
                    "Cannot set rate for {name} to {rate} which is outside of minRate and maxRate {min} {max}"
                );
            } else if rate != entry.known.rate {
                entry.set(bus, "Rate", rate.into());
            }
        });
    }

    pub fn set_shuffle(&self, player: &str, shuffle: bool) {
        self.with(player, move |entry, bus| {
            if entry.allow(bus, |p| p.shuffle_supported, "shuffleSupported", "set shuffle")
                && entry.allow(bus, |p| p.can_control, "canControl", "set shuffle")
            {
                entry.set(bus, "Shuffle", shuffle.into());
            }
        });
    }

    pub fn set_fullscreen(&self, player: &str, fullscreen: bool) {
        self.with(player, move |entry, bus| {
            if entry.allow(bus, |p| p.can_set_fullscreen, "canSetFullscreen", "set fullscreen") {
                entry.app.put("Fullscreen", fullscreen.into());
                entry.app.write(bus, "Fullscreen", fullscreen.into());
            }
        });
    }
}

/// Whole milliseconds: some players take nothing finer.
fn microseconds(seconds: f64) -> i64 {
    ((seconds * 1000.0) as i64).saturating_mul(1000)
}

const APP_PROPERTIES: &[Prop] = &[
    required("Identity", "s"),
    optional("DesktopEntry", "s"),
    optional("CanQuit", "b"),
    optional("CanRaise", "b"),
    optional("Fullscreen", "b"),
    optional("CanSetFullscreen", "b"),
    optional("SupportedUriSchemes", "as"),
    optional("SupportedMimeTypes", "as"),
];

const PLAYER_PROPERTIES: &[Prop] = &[
    required("CanControl", "b"),
    required("CanPlay", "b"),
    required("CanPause", "b"),
    required("CanSeek", "b"),
    required("CanGoNext", "b"),
    required("CanGoPrevious", "b"),
    optional("Position", "x"),
    optional("Volume", "d"),
    required("Metadata", "a{sv}"),
    // On the bus they are called as they are in QML.
    required("PlaybackStatus", "s").checked(|value| value.as_str().and_then(PlaybackState::from_name).is_some()),
    optional("LoopStatus", "s").checked(|value| value.as_str().and_then(LoopState::from_name).is_some()),
    optional("Rate", "d"),
    optional("MinimumRate", "d"),
    optional("MaximumRate", "d"),
    optional("Shuffle", "b"),
];

/// What tells one track from another.
#[derive(Clone, Default, PartialEq)]
struct Track {
    id: String,
    url: String,
    title: String,
}

struct Entry {
    app: Props<Service>,
    player: Props<Service>,
    seeked: crate::dbus::SubscriptionId,
    known: Player,
    announced: bool,
    track: Track,
    metadata: Option<Value>,
    position_at: Option<Instant>,
    /// This update supplied the position or already asked for it.
    position_covered: bool,
    /// The track changed while the playback state did not, yet.
    track_changed_before_state: bool,
}

struct Service {
    events: EventSender<MprisEvent>,
    players: BTreeMap<String, Entry>,
}

impl Service {
    fn new(bus: &mut Bus<Self>, events: EventSender<MprisEvent>) -> Self {
        bus.watch_names(NAMESPACE, |state, bus, name, old, new| {
            if !old.is_empty() {
                state.remove(bus, name);
            }
            if !new.is_empty() {
                state.add(bus, name);
            }
        });
        bus.list_names(|state, bus, names| {
            for name in names.iter().filter(|name| name.starts_with(NAMESPACE)) {
                state.add(bus, name);
            }
        });
        Self { events, players: BTreeMap::new() }
    }

    fn add(&mut self, bus: &mut Bus<Self>, name: &str) {
        if self.players.contains_key(name) {
            return;
        }
        log!(bus.logger, WATCHER, Debug, "Registering MprisPlayer {name}");
        let app = Target::new(name, PATH, NAMESPACE);
        let player = app.with_interface(PLAYER_INTERFACE);
        let seeked = bus.subscribe(SignalRule::of(&player, "Seeked"), {
            let key = name.to_owned();
            move |state, _, message| {
                if let (Some(entry), Ok(position)) = (state.players.get_mut(&key), message.decode_body::<i64>()) {
                    entry.player.put("Position", position.into());
                    entry.position_at = Some(Instant::now());
                }
            }
        });
        let key = name.to_owned();
        let app = Props::follow(
            bus,
            app,
            APP_PROPERTIES,
            move |state| state.players.get_mut(&key).map(|entry| &mut entry.app),
            |_, _, _| {},
        );
        let key = name.to_owned();
        let notified = name.to_owned();
        let player = Props::follow(
            bus,
            player,
            PLAYER_PROPERTIES,
            move |state| state.players.get_mut(&key).map(|entry| &mut entry.player),
            move |state, bus, event| {
                if let Some(entry) = state.players.get_mut(&notified) {
                    entry.updated(bus, &event);
                }
            },
        );
        let entry = Entry {
            app,
            player,
            seeked,
            known: Player::default(),
            announced: false,
            track: Track::default(),
            metadata: None,
            position_at: None,
            position_covered: false,
            track_changed_before_state: false,
        };
        self.players.insert(name.to_owned(), entry);
    }

    fn remove(&mut self, bus: &mut Bus<Self>, name: &str) {
        let Some(entry) = self.players.remove(name) else { return };
        bus.unsubscribe(entry.seeked);
        entry.app.close(bus);
        entry.player.close(bus);
        if entry.announced {
            self.events.send(MprisEvent::PlayerRemoved(name.to_owned()));
        }
        log!(bus.logger, WATCHER, Debug, "Unregistered MprisPlayer {name}");
    }
}

impl Entry {
    fn updated(&mut self, bus: &mut Bus<Service>, event: &PropsEvent) {
        let has = |name: &'static str| match event {
            PropsEvent::Ready => self.player.exists(name),
            PropsEvent::Updated(names) => names.contains(&name),
            PropsEvent::Failed => false,
        };
        let (position, playback) = (has("Position"), has("PlaybackStatus"));
        let position = position && self.player.get("Position").is_some();
        self.position_covered = position || playback;
        if position {
            self.position_at = Some(Instant::now());
        }
        if playback {
            if !position {
                self.player.read(bus, "Position");
            }
            if !matches!(event, PropsEvent::Ready) || !position {
                // YouTube takes a while longer to update it.
                let name = self.player.target.service.clone();
                bus.after(Duration::from_millis(100), move |state, bus| {
                    if let Some(entry) = state.players.get(&*name) {
                        entry.player.read(bus, "Position");
                    }
                });
            }
            // Jellyfin has the length of a track only once it plays, and doesn't say so.
            if std::mem::take(&mut self.track_changed_before_state) {
                self.player.read(bus, "Metadata");
            }
        }
    }

    fn allow(&self, bus: &Bus<Service>, allowed: fn(&Player) -> bool, needs: &str, what: &str) -> bool {
        let allowed = allowed(&self.known);
        if !allowed {
            let name = &self.player.target.service;
            log!(bus.logger, DEFAULT, Warning, "Cannot {} on {name} because {needs} is false.", what.to_lowercase());
        }
        allowed
    }

    fn call(&self, bus: &mut Bus<Service>, target: &Target, method: &'static str, body: &impl EncodeBody) {
        let player = target.service.clone();
        bus.call(target, method, body, move |_, bus, reply| {
            if let Err(error) = reply {
                log!(bus.logger, PLAYER, Debug, "Calling {method} on {player} failed: {}", error_text(&error));
            }
        });
    }

    fn call_player(&self, bus: &mut Bus<Service>, method: &'static str, body: &impl EncodeBody) {
        self.call(bus, &self.player.target, method, body);
    }

    /// Sets a property of the player, and shows it as set.
    fn set(&mut self, bus: &mut Bus<Service>, name: &'static str, value: Value) {
        self.player.put(name, value.clone());
        self.player.write(bus, name, value);
    }

    fn set_position(&mut self, bus: &mut Bus<Service>, position: f64) {
        if !self.allow(bus, |p| p.position.is_supported(), "positionSupported", "set position")
            || !self.allow(bus, |p| p.can_seek, "canSeek", "set position")
        {
            return;
        }
        let target = microseconds(position);
        match ObjectPath::new(self.track.id.as_str()) {
            Ok(track) => self.call_player(bus, "SetPosition", &(track, target)),
            // Without a track it can only be moved from where it is.
            Err(_) => {
                let now = self.known.position.milliseconds(Instant::now()).saturating_mul(1000);
                self.call_player(bus, "Seek", &(target.saturating_sub(now),));
            }
        }
        self.player.put("Position", target.into());
        self.position_at = Some(Instant::now());
    }

    fn set_playback_state(&self, bus: &mut Bus<Service>, state: PlaybackState) {
        if state == self.known.playback_state {
            return;
        }
        let (allowed, needs, method): (fn(&Player) -> bool, _, _) = match state {
            PlaybackState::Stopped => (|p| p.can_control, "canControl", "Stop"),
            PlaybackState::Playing => (|p| p.can_play, "canPlay", "Play"),
            PlaybackState::Paused => (|p| p.can_pause, "canPause", "Pause"),
        };
        if self.allow(bus, allowed, needs, method) {
            self.call_player(bus, method, &());
        }
    }

    /// Notes another track. Some players lack an id or URL or never change them.
    fn update_track(&mut self, bus: &mut Bus<Service>) -> bool {
        let covered = std::mem::take(&mut self.position_covered);
        let metadata = self.player.get("Metadata");
        if metadata == self.metadata.as_ref() {
            return false;
        }
        self.metadata = metadata.cloned();
        let metadata = metadata_map(self.metadata.as_ref());
        let text = |name: &str| metadata.get(name).and_then(Variant::to_text);
        let track = Track {
            id: text("mpris:trackid").unwrap_or_default(),
            url: text("xesam:url").unwrap_or_else(|| self.track.url.clone()),
            title: text("xesam:title").unwrap_or_else(|| self.track.title.clone()),
        };
        if track == self.track {
            return false;
        }
        self.track = track;
        self.track_changed_before_state = true;
        if !covered {
            self.player.read(bus, "Position");
        }
        true
    }

    fn read(&self, unique_id: u32) -> Player {
        let (app, player) = (&self.app, &self.player);
        let can_control = player.bool("CanControl");
        let can = |name| can_control && player.bool(name);
        let (can_play, can_pause) = (can("CanPlay"), can("CanPause"));
        let playback_state = PlaybackState::from_name(&player.str("PlaybackStatus"));
        let playback_state = playback_state.unwrap_or(PlaybackState::Stopped);
        let is_playing = playback_state == PlaybackState::Playing;
        let number = |name| if player.get(name).is_some() { player.f64(name) } else { 1.0 };
        let rate = number("Rate");
        let metadata = metadata_map(player.get("Metadata"));
        let text = |name: &str| metadata.get(name).and_then(Variant::to_text).unwrap_or_default();
        let artists = match metadata.get("xesam:artist") {
            Some(Variant::List(artists)) => artists.iter().filter_map(Variant::to_text).collect::<Vec<_>>().join(", "),
            artist => artist.and_then(Variant::to_text).unwrap_or_default(),
        };
        let length = match metadata.get("mpris:length") {
            // Text that is no number counts as 0.
            Some(length @ Variant::String(_)) => Some(length.to_int().unwrap_or_default()),
            length => length.and_then(Variant::to_int).filter(|length| *length != -1),
        };
        Player {
            can_control,
            can_play,
            can_pause,
            can_toggle_playing: if is_playing { can_pause } else { can_play },
            can_seek: can("CanSeek"),
            can_go_next: can("CanGoNext"),
            can_go_previous: can("CanGoPrevious"),
            can_quit: app.bool("CanQuit"),
            can_raise: app.bool("CanRaise"),
            can_set_fullscreen: app.bool("CanSetFullscreen"),
            identity: app.str("Identity"),
            desktop_entry: app.str("DesktopEntry"),
            position: Position {
                base: player.get("Position").and_then(Value::as_i64).unwrap_or_default(),
                at: self.position_at,
                rate,
                state: playback_state,
            },
            length: length.map(|length| (length / 1000) as f64 / 1000.0),
            volume: number("Volume"),
            volume_supported: player.exists("Volume"),
            unique_id,
            track_title: text("xesam:title"),
            track_artist: artists,
            track_album: text("xesam:album"),
            track_album_artist: text("xesam:albumArtist"),
            track_art_url: text("mpris:artUrl"),
            metadata,
            playback_state,
            is_playing,
            loop_state: LoopState::from_name(&player.str("LoopStatus")).unwrap_or(LoopState::None),
            loop_supported: player.exists("LoopStatus"),
            rate,
            min_rate: number("MinimumRate"),
            max_rate: number("MaximumRate"),
            shuffle: player.bool("Shuffle"),
            shuffle_supported: player.exists("Shuffle"),
            fullscreen: app.bool("Fullscreen"),
            supported_uri_schemes: app.strings("SupportedUriSchemes"),
            supported_mime_types: app.strings("SupportedMimeTypes"),
        }
    }
}

fn metadata_map(value: Option<&Value>) -> VariantMap {
    match value.cloned().map(Variant::from) {
        Some(Variant::Map(map)) => map,
        _ => VariantMap::new(),
    }
}

impl State for Service {
    fn settle(&mut self, bus: &mut Bus<Self>) {
        for (name, entry) in &mut self.players {
            if !entry.player.is_ready() {
                continue;
            }
            let track_changed = entry.update_track(bus);
            let unique_id = entry.known.unique_id.wrapping_add(track_changed.into());
            let player = entry.read(unique_id);
            if entry.announced {
                if track_changed {
                    self.events.send(MprisEvent::TrackChanged(name.clone()));
                }
                for change in entry.known.changes_to(&player) {
                    self.events.send(MprisEvent::PlayerChanged(name.clone(), change));
                }
                if track_changed {
                    self.events.send(MprisEvent::PostTrackChanged(name.clone()));
                }
            } else {
                entry.announced = true;
                self.events.send(MprisEvent::PlayerAdded(name.clone(), Box::new(player.clone())));
            }
            entry.known = player;
        }
    }
}
