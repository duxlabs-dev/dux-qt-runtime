// Ported from src/services/mpris of dux-qt-runtime (LGPL-3.0-only).
use super::*;

pub(super) fn register(e: &Engine) {
    e.register(
        "Quickshell.Services.Mpris",
        &[],
        &[
            ("MprisPlaybackState", &MPRIS_PLAYBACK_STATE),
            ("MprisLoopState", &MPRIS_LOOP_STATE),
            ("MprisPlayer", &MPRIS_PLAYER),
            ("Mpris", &MPRIS),
        ],
    );
}

class! {
    MPRIS_PLAYBACK_STATE "MprisPlaybackState", mod mpris_playback_state {
        qt: "qs::service::mpris::MprisPlaybackState";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Stopped",
                1 => "Playing",
                2 => "Paused",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Stopped = 0,
                Playing = 1,
                Paused = 2,
            }
        }
    }
}

class! {
    MPRIS_LOOP_STATE "MprisLoopState", mod mpris_loop_state {
        qt: "qs::service::mpris::MprisLoopState";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "None",
                1 => "Track",
                2 => "Playlist",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                None = 0,
                Track = 1,
                Playlist = 2,
            }
        }
    }
}

class! {
    MPRIS_PLAYER "MprisPlayer", mod mpris_player {
        qt: "qs::service::mpris::MprisPlayer";
        kind: Kind::Abstract("MprisPlayers can only be acquired from Mpris");
        state: |_| Rc::new(Player::default());
        props {
            CAN_CONTROL "canControl": Ty::Bool, flag::READONLY;
            CAN_PLAY "canPlay": Ty::Bool, flag::READONLY;
            CAN_PAUSE "canPause": Ty::Bool, flag::READONLY;
            CAN_TOGGLE_PLAYING "canTogglePlaying": Ty::Bool, flag::READONLY;
            CAN_SEEK "canSeek": Ty::Bool, flag::READONLY;
            CAN_GO_NEXT "canGoNext": Ty::Bool, flag::READONLY;
            CAN_GO_PREVIOUS "canGoPrevious": Ty::Bool, flag::READONLY;
            CAN_QUIT "canQuit": Ty::Bool, flag::READONLY;
            CAN_RAISE "canRaise": Ty::Bool, flag::READONLY;
            CAN_SET_FULLSCREEN "canSetFullscreen": Ty::Bool, flag::READONLY;
            IDENTITY "identity": Ty::String, flag::READONLY;
            DESKTOP_ENTRY "desktopEntry": Ty::String, flag::READONLY;
            DBUS_NAME "dbusName": Ty::String, flag::READONLY;
            POSITION "position": Ty::Real, flag::COMPUTED;
            POSITION_SUPPORTED "positionSupported": Ty::Bool, flag::READONLY;
            LENGTH "length": Ty::Real, flag::READONLY | flag::COMPUTED;
            LENGTH_SUPPORTED "lengthSupported": Ty::Bool, flag::READONLY;
            VOLUME "volume": Ty::Real;
            VOLUME_SUPPORTED "volumeSupported": Ty::Bool, flag::READONLY;
            METADATA "metadata": Ty::Var, flag::READONLY;
            UNIQUE_ID "uniqueId": Ty::Int, flag::READONLY;
            TRACK_TITLE "trackTitle": Ty::String, flag::READONLY;
            TRACK_ARTIST "trackArtist": Ty::String, flag::READONLY;
            TRACK_ARTISTS "trackArtists": Ty::String, flag::READONLY;
            TRACK_ALBUM "trackAlbum": Ty::String, flag::READONLY;
            TRACK_ALBUM_ARTIST "trackAlbumArtist": Ty::String, flag::READONLY;
            TRACK_ART_URL "trackArtUrl": Ty::String, flag::READONLY;
            PLAYBACK_STATE "playbackState": Ty::Enum("Enum");
            IS_PLAYING "isPlaying": Ty::Bool;
            LOOP_STATE "loopState": Ty::Enum("Enum");
            LOOP_SUPPORTED "loopSupported": Ty::Bool, flag::READONLY;
            RATE "rate": Ty::Real;
            MIN_RATE "minRate": Ty::Real, flag::READONLY;
            MAX_RATE "maxRate": Ty::Real, flag::READONLY;
            SHUFFLE "shuffle": Ty::Bool;
            SHUFFLE_SUPPORTED "shuffleSupported": Ty::Bool, flag::READONLY;
            FULLSCREEN "fullscreen": Ty::Bool;
            SUPPORTED_URI_SCHEMES "supportedUriSchemes": Ty::Array, flag::READONLY;
            SUPPORTED_MIME_TYPES "supportedMimeTypes": Ty::Array, flag::READONLY;
        }
        signals {
            TRACK_CHANGED "trackChanged";
            POST_TRACK_CHANGED "postTrackChanged";
            READY "ready";
        }
        methods {
            "raise" => |o, a| command!(o, a, dux_services::mpris::Mpris, |s| {
                s.raise(&o.string(mpris_player::DBUS_NAME));
            });
            "quit" => |o, a| command!(o, a, dux_services::mpris::Mpris, |s| {
                s.quit(&o.string(mpris_player::DBUS_NAME));
            });
            "openUri" => |o, a| command!(o, a, dux_services::mpris::Mpris, |s| {
                s.open_uri(&o.string(mpris_player::DBUS_NAME), &arg(a, 0).to_string());
            });
            "next" => |o, a| command!(o, a, dux_services::mpris::Mpris, |s| {
                s.next(&o.string(mpris_player::DBUS_NAME));
            });
            "previous" => |o, a| command!(o, a, dux_services::mpris::Mpris, |s| {
                s.previous(&o.string(mpris_player::DBUS_NAME));
            });
            "seek" => |o, a| command!(o, a, dux_services::mpris::Mpris, |s| {
                s.seek(&o.string(mpris_player::DBUS_NAME), arg(a, 0).number());
            });
            "play" => |o, a| command!(o, a, dux_services::mpris::Mpris, |s| {
                s.play(&o.string(mpris_player::DBUS_NAME));
            });
            "pause" => |o, a| command!(o, a, dux_services::mpris::Mpris, |s| {
                s.pause(&o.string(mpris_player::DBUS_NAME));
            });
            "stop" => |o, a| command!(o, a, dux_services::mpris::Mpris, |s| {
                s.stop(&o.string(mpris_player::DBUS_NAME));
            });
            "togglePlaying" => |o, a| command!(o, a, dux_services::mpris::Mpris, |s| {
                s.toggle_playing(&o.string(mpris_player::DBUS_NAME));
            });
        }
    }
}

class! {
    MPRIS "Mpris", mod manager {
        qt: "qs::service::mpris::MprisQml";
        kind: Kind::Singleton;
        state: |_| Rc::new(Root);
        props {
            PLAYERS "players": Ty::Object("ObjectModel"), flag::READONLY;
        }
    }
}
struct Root;
impl Native for Root {
    fn begin(&self, o: &Obj) {
        model(o, manager::PLAYERS);
        #[cfg(target_os = "linux")]
        linux::start(o);
    }
}
#[derive(Default)]
struct Player {
    length: Cell<Option<f64>>,
    #[cfg(target_os = "linux")]
    position: Cell<Option<dux_services::mpris::Position>>,
}
impl Native for Player {
    fn read(&self, _: &Obj, slot: Slot) -> Value {
        if slot == mpris_player::LENGTH
            && let Some(seconds) = self.length.get()
        {
            return seconds.into();
        }
        #[cfg(target_os = "linux")]
        if let Some(p) = self.position.get() {
            return p.seconds(std::time::Instant::now()).into();
        }
        0.into()
    }
    #[cfg(target_os = "linux")]
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        use dux_services::mpris::{LoopState, Mpris, PlaybackState};
        use mpris_player::*;
        let s = o.engine().provided::<Mpris>()?;
        let id = o.string(DBUS_NAME);
        match slot {
            VOLUME => s.set_volume(&id, v.number()),
            POSITION => s.set_position(&id, v.number()),
            PLAYBACK_STATE => s.set_playback_state(&id, PlaybackState::from_number(v.number() as i64)?),
            LOOP_STATE => s.set_loop_state(&id, LoopState::from_number(v.number() as i64)?),
            IS_PLAYING => {
                if v.truthy() {
                    s.play(&id)
                } else {
                    s.pause(&id)
                }
            }
            RATE => s.set_rate(&id, v.number()),
            FULLSCREEN => s.set_fullscreen(&id, v.truthy()),
            SHUFFLE => s.set_shuffle(&id, v.truthy()),
            _ => return Some(v),
        }
        None
    }
}
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use dux_services::mpris as api;
    pub(super) fn start(o: &Obj) {
        let (env, log) = environment(o);
        listen!(o, api::Mpris, Rc::new(api::Mpris::start(&env, &log, o.engine().waker())), event);
    }
    fn event(o: &Obj, event: api::MprisEvent) {
        use api::MprisEvent::*;
        use mpris_player::*;
        let players = rows(o, manager::PLAYERS);
        let find = |id: &str| players.iter().find(|p| &*p.string(DBUS_NAME) == id);
        match event {
            PlayerAdded(id, data) => {
                let p = child(o, &MPRIS_PLAYER);
                publish(&p, DBUS_NAME, id);
                fill_mpris_player(&p, *data);
                append(o, manager::PLAYERS, &p);
                p.emit(READY, &[]);
            }
            PlayerRemoved(id) => {
                if let Some(p) = find(&id) {
                    remove(o, manager::PLAYERS, p);
                    p.destroy()
                }
            }
            PlayerChanged(id, change) => {
                if let Some(p) = find(&id) {
                    change_mpris_player(p, change)
                }
            }
            TrackChanged(id) => {
                if let Some(p) = find(&id) {
                    p.emit(TRACK_CHANGED, &[])
                }
            }
            PostTrackChanged(id) => {
                if let Some(p) = find(&id) {
                    p.emit(POST_TRACK_CHANGED, &[])
                }
            }
        }
    }
    fn position(o: &Obj, p: api::Position) {
        o.state::<Player>().unwrap().position.set(Some(p));
        publish(o, mpris_player::POSITION_SUPPORTED, p.is_supported());
        o.announce(mpris_player::POSITION);
        if !o.flag(mpris_player::LENGTH_SUPPORTED) {
            o.announce(mpris_player::LENGTH)
        }
    }
    projection! { fill_mpris_player, change_mpris_player, Player, PlayerChange, |o, v| {
        can_control / CanControl => publish(o, mpris_player::CAN_CONTROL, v);
        can_play / CanPlay => publish(o, mpris_player::CAN_PLAY, v);
        can_pause / CanPause => publish(o, mpris_player::CAN_PAUSE, v);
        can_toggle_playing / CanTogglePlaying => publish(o, mpris_player::CAN_TOGGLE_PLAYING, v);
        can_seek / CanSeek => publish(o, mpris_player::CAN_SEEK, v);
        can_go_next / CanGoNext => publish(o, mpris_player::CAN_GO_NEXT, v);
        can_go_previous / CanGoPrevious => publish(o, mpris_player::CAN_GO_PREVIOUS, v);
        can_quit / CanQuit => publish(o, mpris_player::CAN_QUIT, v);
        can_raise / CanRaise => publish(o, mpris_player::CAN_RAISE, v);
        can_set_fullscreen / CanSetFullscreen => publish(o, mpris_player::CAN_SET_FULLSCREEN, v);
        identity / Identity => publish(o, mpris_player::IDENTITY, v);
        desktop_entry / DesktopEntry => publish(o, mpris_player::DESKTOP_ENTRY, v);
        position / Position => position(o, v);
        length / Length => {
            o.state::<Player>().unwrap().length.set(v);
            publish(o, mpris_player::LENGTH_SUPPORTED, v.is_some());
            o.announce(mpris_player::LENGTH);
        };
        volume / Volume => publish(o, mpris_player::VOLUME, v);
        volume_supported / VolumeSupported => publish(o, mpris_player::VOLUME_SUPPORTED, v);
        unique_id / UniqueId => publish(o, mpris_player::UNIQUE_ID, v);
        metadata / Metadata => publish(o, mpris_player::METADATA, crate::variant::variant_map(o, &v));
        track_title / TrackTitle => publish(o, mpris_player::TRACK_TITLE, v);
        track_artist / TrackArtist => {
            publish(o, mpris_player::TRACK_ARTISTS, Value::str(&v));
            publish(o, mpris_player::TRACK_ARTIST, v)
        };
        track_album / TrackAlbum => publish(o, mpris_player::TRACK_ALBUM, v);
        track_album_artist / TrackAlbumArtist => publish(o, mpris_player::TRACK_ALBUM_ARTIST, v);
        track_art_url / TrackArtUrl => publish(o, mpris_player::TRACK_ART_URL, v);
        playback_state / PlaybackState => publish(o, mpris_player::PLAYBACK_STATE, v as i32);
        is_playing / IsPlaying => publish(o, mpris_player::IS_PLAYING, v);
        loop_state / LoopState => publish(o, mpris_player::LOOP_STATE, v as i32);
        loop_supported / LoopSupported => publish(o, mpris_player::LOOP_SUPPORTED, v);
        rate / Rate => publish(o, mpris_player::RATE, v);
        min_rate / MinRate => publish(o, mpris_player::MIN_RATE, v);
        max_rate / MaxRate => publish(o, mpris_player::MAX_RATE, v);
        shuffle / Shuffle => publish(o, mpris_player::SHUFFLE, v);
        shuffle_supported / ShuffleSupported => publish(o, mpris_player::SHUFFLE_SUPPORTED, v);
        fullscreen / Fullscreen => publish(o, mpris_player::FULLSCREEN, v);
        supported_uri_schemes / SupportedUriSchemes => {
            publish(o, mpris_player::SUPPORTED_URI_SCHEMES, v.iter().map(Value::str).collect::<Vec<_>>())
        };
        supported_mime_types / SupportedMimeTypes => {
            publish(o, mpris_player::SUPPORTED_MIME_TYPES, v.iter().map(Value::str).collect::<Vec<_>>())
        };
    }}
    #[test]
    fn player_events() {
        let o = crate::tests::qml(
            "import Quickshell.Services.Mpris\nScope { property var players: Mpris.players; property int count: players.values.length }",
        );
        use api::MprisEvent;
        let model = o.get_named("players").unwrap().as_object().unwrap();
        event(&model.parent().unwrap(), MprisEvent::PlayerAdded("test".into(), Default::default()));
        event(
            &model.parent().unwrap(),
            MprisEvent::PlayerChanged(
                "test".into(),
                dux_services::mpris::PlayerChange::TrackTitle("test track".into()),
            ),
        );
        let item = values(&model, &model.get(crate::models::object::VALUES))[0].as_object().unwrap();
        assert_eq!(item.string(mpris_player::TRACK_TITLE).as_ref(), "test track");
        assert_eq!(o.get_named("count").unwrap().number(), 1.);
        event(&model.parent().unwrap(), MprisEvent::PlayerRemoved("test".into()));
        assert_eq!(o.get_named("count").unwrap().number(), 0.);
    }
}
