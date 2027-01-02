use super::*;
use output::audio as out;
class! {
    pub PLAYER "MediaPlayer":dux_engine::builtin::QT_OBJECT,mod player{
        state: |_|Rc::new(Player::default());
        props{
            SOURCE "source":Ty::Url;
            AUTO "autoPlay":Ty::Bool;
            LOOPS "loops":Ty::Int=>Def::Num(1.);
            DURATION "duration":Ty::Real,flag::READONLY|flag::VALUED;
            POSITION "position":Ty::Real,flag::VALUED;
            BUFFER "bufferProgress":Ty::Real,flag::READONLY|flag::VALUED;
            AUDIO "hasAudio":Ty::Bool,flag::READONLY|flag::VALUED;
            VIDEO "hasVideo":Ty::Bool,flag::READONLY|flag::VALUED;
            SEEKABLE "seekable":Ty::Bool,flag::READONLY|flag::VALUED;
            PLAYING "playing":Ty::Bool,flag::READONLY;
            RATE "playbackRate":Ty::Real,flag::VALUED=>Def::Num(1.);
            STATE "playbackState":Ty::Enum("PlaybackState"),flag::READONLY|flag::VALUED;
            STATUS "mediaStatus":Ty::Enum("MediaStatus"),flag::READONLY|flag::VALUED;
            META "metaData":Ty::Var,flag::READONLY;
            ERROR "error":Ty::Enum("Error"),flag::READONLY;
            MESSAGE "errorString":Ty::String,flag::READONLY;
            VIDEO_OUT "videoOutput":Ty::Object("");
            AUDIO_OUT "audioOutput":Ty::Object("AudioOutput");
            BUFFER_OUT "audioBufferOutput":Ty::Object("");
            AUDIOS "audioTracks":Ty::Array,flag::READONLY;
            VIDEOS "videoTracks":Ty::Array,flag::READONLY;
            TEXTS "subtitleTracks":Ty::Array,flag::READONLY;
            A_TRACK "activeAudioTrack":Ty::Int=>Def::Num(-1.);
            V_TRACK "activeVideoTrack":Ty::Int=>Def::Num(-1.);
            S_TRACK "activeSubtitleTrack":Ty::Int=>Def::Num(-1.);
            AVAILABLE "pitchCompensationAvailability":Ty::Enum("PitchCompensationAvailability"),flag::READONLY=>Def::Num(1.);
            PITCH "pitchCompensation":Ty::Bool=>Def::Bool(true);
            OPTIONS "playbackOptions":Ty::Var;
        }
        signals{FAILED "errorOccurred"("error","errorString");}
        methods{
            "play"=>|o,_|{control(o,1);Ok(Value::Undefined)};
            "pause"=>|o,_|{control(o,2);Ok(Value::Undefined)};
            "stop"=>|o,_|{control(o,0);Ok(Value::Undefined)};
            "setPosition"=>|o,a|{o.set(POSITION,first(a));Ok(Value::Undefined)};
            "setPlaybackRate"=>|o,a|{o.set(RATE,first(a));Ok(Value::Undefined)};
            "setSource"=>|o,a|{o.set(SOURCE,Value::Url(first(a).text()));Ok(Value::Undefined)};
            "setPitchCompensation"=>|o,a|{o.set(PITCH,first(a));Ok(Value::Undefined)};
            "setPlaybackOptions"=>|o,a|{o.set(OPTIONS,first(a));Ok(Value::Undefined)};
            "resetPlaybackOptions"=>|o,_|{o.set(OPTIONS,Value::Undefined);Ok(Value::Undefined)};
        }
        enums{
            "PlaybackState"{StoppedState=0,PlayingState=1,PausedState=2}
            "MediaStatus"{NoMedia=0,LoadingMedia=1,LoadedMedia=2,StalledMedia=3,BufferingMedia=4,BufferedMedia=5,EndOfMedia=6,InvalidMedia=7}
            "Error"{NoError=0,ResourceError=1,FormatError=2,NetworkError=3,AccessDeniedError=4}
            "Loops"{Infinite=-1,Once=1}
            "PitchCompensationAvailability"{AlwaysOn=0,Available=1,Unavailable=2}
        }
    }
}
use self::player::*;
#[derive(Default)]
struct Player {
    session: RefCell<Option<Session>>,
    /// Where the pictures are drawn that a decoder's thread copies for it.
    surface: RefCell<Option<Rc<dyn dux_scene::VideoSurface>>>,
    /// The same, for as long as an output shows what is on it.
    shown: RefCell<std::rc::Weak<video::Screen>>,
    outputs: RefCell<Vec<(WeakObj, u64)>>,
    wanted: Cell<i32>,
    repeats: Cell<i32>,
    silent: Cell<bool>,
    /// It has played, so that it doesn't wait for its first data again.
    played: Cell<bool>,
    generation: Cell<u64>,
}
fn state(o: &Obj) -> &Player {
    o.state().unwrap()
}
fn send(o: &Obj, c: Command) {
    if let Some(s) = state(o).session.borrow().as_ref() {
        s.send(c)
    }
}
fn gain(o: &Obj) -> f64 {
    o.obj(AUDIO_OUT).filter(|a| !a.flag(out::MUTED)).map_or(0., |a| a.num(out::VOLUME))
}
fn target(o: &Obj) -> Option<String> {
    o.obj(AUDIO_OUT).map(|a| output::target(&a, out::DEVICE))
}
impl Player {
    fn disconnect(&self) {
        for (obj, id) in self.outputs.take() {
            obj.disconnect(id);
        }
    }
    fn listen(&self, o: &Obj) {
        self.disconnect();
        if let Some(a) = o.obj(AUDIO_OUT) {
            for slot in [out::VOLUME, out::MUTED, out::DEVICE] {
                let weak = o.downgrade();
                let id = a.on(SigId::changed(slot), move |_, _| {
                    if let Some(o) = weak.upgrade() {
                        if slot == out::DEVICE {
                            send(&o, Command::Device(target(&o).unwrap_or_default()))
                        } else {
                            state(&o).volume(&o)
                        }
                    }
                });
                self.outputs.borrow_mut().push((a.downgrade(), id))
            }
        }
    }
    fn volume(&self, o: &Obj) {
        if self.silent.get() && gain(o) > 0. && self.session.borrow().is_some() {
            // The first audible frame needs a real sink. Reopen at the
            // playhead so a muted wallpaper can start with no sound server.
            let (wanted, repeats, ms) = (self.wanted.get(), self.repeats.get(), o.num(POSITION) as i64);
            self.load(o);
            self.wanted.set(wanted);
            self.repeats.set(repeats);
            if repeats > 0 {
                self.loop_on(o)
            }
            if ms > 0 {
                send(o, Command::Seek(ms, o.num(RATE)))
            }
        } else {
            send(o, Command::Volume(gain(o)))
        }
    }
    fn load(&self, o: &Obj) {
        self.session.take();
        self.repeats.set(0);
        self.played.set(false);
        let id = o.engine().next_id();
        self.generation.set(id);
        let url = resolved(o, SOURCE);
        let empty = o.string(SOURCE).is_empty();
        self.wanted.set(i32::from(!empty && o.flag(AUTO)));
        if let Some(v) = o.obj(VIDEO_OUT) {
            video::clear(&v)
        }
        position(o, 0);
        o.set_together(&[
            (PLAYING, false.into()),
            (STATE, 0.into()),
            (ERROR, 0.into()),
            (MESSAGE, Value::str("")),
            (BUFFER, 0.into()),
        ]);
        if o.is_destroyed() || self.generation.get() != id {
            return;
        }
        // What is known of the media stays until the next is, so that a wallpaper doesn't fade in between.
        if empty {
            self.surface.take();
            unknown(o);
            if o.obj(VIDEO_OUT).is_some() {
                platform::warm_up(|| {
                    let takes = video::surface(o).map(|s| platform::Takes::of(&*s)).unwrap_or_default();
                    (takes, session::alive(o.engine()))
                })
            }
        }
        o.set(STATUS, i32::from(!empty));
        if empty || o.is_destroyed() || self.generation.get() != id {
            return;
        }
        let audio = target(o).filter(|_| gain(o) > 0.);
        self.silent.set(audio.is_none());
        // Linux asks the GPU, which sound has no need of.
        let drawn = cfg!(target_os = "macos") || o.obj(VIDEO_OUT).is_some();
        self.surface.replace(drawn.then(|| video::surface(o)).flatten());
        let session = Session::new(o, url, audio, None, self.takes());
        session.send(Command::Volume(gain(o)));
        self.session.replace(Some(session));
        if o.num(RATE) != 1. {
            send(o, Command::Seek(0, o.num(RATE)))
        }
        if o.num(LOOPS) != 1. {
            self.loop_on(o)
        }
    }
}
/// Nothing is known of the media.
fn unknown(o: &Obj) {
    let none = || Value::Array(Rc::default());
    o.set_together(&[
        (DURATION, 0.into()),
        (SEEKABLE, false.into()),
        (AUDIO, false.into()),
        (VIDEO, false.into()),
        (AUDIOS, none()),
        (VIDEOS, none()),
        (TEXTS, none()),
        (A_TRACK, (-1).into()),
        (V_TRACK, (-1).into()),
        (S_TRACK, (-1).into()),
        (META, metadata::make(o, 0)),
    ]);
}
impl Player {
    /// Has the stream start again as often as is left.
    fn loop_on(&self, o: &Obj) {
        let all = o.num(LOOPS) as i32;
        send(o, Command::Loops(if all < 0 { -1 } else { (all - 1 - self.repeats.get()).max(0) }))
    }
    /// For an output to show a picture on.
    fn on_show(&self) -> Option<Rc<video::Screen>> {
        let surface = self.surface.borrow().clone()?;
        let mut shown = self.shown.borrow_mut();
        let now = shown.upgrade().filter(|s| s.is_on(&surface)).unwrap_or_else(|| Rc::new(video::Screen(surface)));
        *shown = Rc::downgrade(&now);
        Some(now)
    }
    fn takes(&self) -> platform::Takes {
        self.surface.borrow().as_ref().map(|s| platform::Takes::of(&**s)).unwrap_or_default()
    }
}
impl Native for Player {
    fn complete(&self, o: &Obj) {
        self.listen(o);
        self.load(o)
    }
    fn leaving(&self, _: &Obj) {
        self.session.take();
        self.surface.take();
        self.disconnect()
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        match s {
            RATE => Some(v.number().max(0.).into()),
            POSITION if !o.flag(SEEKABLE) || o.num(STATUS) == 1. => None,
            POSITION => Some(v.number().max(0.).min(o.num(DURATION)).floor().into()),
            LOOPS if v.number() == 0. => None,
            _ => Some(v),
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if !o.is_complete() {
            if s == SOURCE {
                o.set(STATUS, i32::from(!o.string(s).is_empty()))
            }
            return;
        }
        match s {
            SOURCE => self.load(o),
            // The one before keeps its last picture, and one that comes while it is paused gets the same.
            VIDEO_OUT if o.num(STATE) == 2. && o.obj(s).is_some() => {
                send(o, Command::Seek(o.num(POSITION) as i64, o.num(RATE)))
            }
            AUDIO_OUT => {
                self.listen(o);
                self.volume(o);
                send(o, Command::Device(target(o).unwrap_or_default()))
            }
            LOOPS => self.loop_on(o),
            POSITION | RATE => {
                send(o, Command::Seek(o.num(POSITION) as i64, o.num(RATE)));
                if s == POSITION && o.num(STATE) != 1. && matches!(o.num(STATUS) as i32, 4..=6) {
                    o.set(STATUS, 2)
                }
            }
            A_TRACK | V_TRACK | S_TRACK if o.num(STATUS) > 1. => send(o, Command::Track(s - A_TRACK, o.num(s) as i32)),
            _ => (),
        }
    }
}
fn position(o: &Obj, ms: i64) {
    if o.num(POSITION) != ms as f64 {
        o.set_quiet(POSITION, ms as f64);
        o.announce(POSITION)
    }
}
pub fn control(o: &Obj, wanted: i32) {
    let s = state(o);
    if matches!(o.num(STATUS) as i32, 0 | 7) {
        return;
    }
    s.wanted.set(wanted);
    if o.num(STATUS) == 1. {
        return;
    }
    let id = s.generation.get();
    if wanted == 1 && o.num(STATUS) == 6. {
        s.repeats.set(0);
        s.loop_on(o);
        send(o, Command::Seek(0, o.num(RATE)));
        position(o, 0)
    }
    o.set_together(&[(PLAYING, (wanted == 1).into()), (STATE, wanted.into())]);
    if id != s.generation.get() || s.wanted.get() != wanted || o.is_destroyed() {
        return;
    }
    send(o, if wanted == 0 { Command::Stop } else { Command::Play(wanted == 1) });
    if wanted != 0 {
        show(o, false)
    }
    if wanted == 1 {
        if s.played.get() {
            o.set_together(&[(BUFFER, 1.into()), (STATUS, 5.into())])
        } else if o.num(STATUS) != 5. {
            o.set(STATUS, 4)
        }
    } else if wanted == 2 && o.num(STATUS) == 6. {
        o.set(STATUS, 5)
    } else if wanted == 0 {
        s.repeats.set(0);
        s.loop_on(o);
        send(o, Command::Seek(0, o.num(RATE)));
        // The picture it stopped at must not come up when it plays again.
        drop(s.session.borrow().as_ref().map(|s| s.frame(true)));
        position(o, 0);
        if let Some(v) = o.obj(VIDEO_OUT) {
            video::clear(&v)
        }
        o.set_together(&[(BUFFER, 0.into()), (STATUS, 2.into())]);
    }
}
/// Puts the next picture that waits, if any, on the output. When several came late each is seen, one after the other,
/// unless only the `latest` is still of use.
fn show(o: &Obj, latest: bool) {
    let s = state(o);
    let out = o.obj(VIDEO_OUT);
    let seen = if latest { video::Seen::Never } else { out.as_ref().map_or(video::Seen::Never, video::seen) };
    if let (video::Seen::Soon, Some(v)) = (seen, &out) {
        return video::follow(v, o);
    }
    let (p, more) = s.session.borrow().as_ref().map_or((None, false), |s| s.frame(seen == video::Seen::Never));
    if let (Some(v), Some(p)) = (out, p) {
        if more {
            video::follow(&v, o)
        }
        let (refused, surface) = (p.0.refused(), s.on_show());
        if !video::show(&v, p, surface) {
            send(o, Command::Plain(refused, s.takes()))
        }
    }
}
/// A picture came, or the one before was drawn.
pub fn next(o: &Obj) {
    if o.num(STATE) != 0. {
        show(o, false)
    }
}
pub fn dispatch(o: &Obj, event: Event) {
    let s = state(o);
    match event {
        Event::Loaded(i) => {
            let id = s.generation.get();
            let tracks = |n: i32| Value::Array(Rc::new((0..n).map(|_| metadata::make(o, i.duration)).collect()));
            o.set_together(&[
                (DURATION, (i.duration as f64).into()),
                (AUDIO, (i.audio > 0).into()),
                (VIDEO, (i.video > 0).into()),
                (SEEKABLE, (i.duration > 0).into()),
                (AUDIOS, tracks(i.audio)),
                (VIDEOS, tracks(i.video)),
                (TEXTS, tracks(i.text)),
                (A_TRACK, if i.audio > 0 { 0.into() } else { (-1).into() }),
                (V_TRACK, if i.video > 0 { 0.into() } else { (-1).into() }),
                (META, metadata::make(o, i.duration)),
            ]);
            if id != s.generation.get() || o.is_destroyed() {
                return;
            }
            o.set(STATUS, 2);
            if s.wanted.get() != 0 && o.num(STATE) == 0. {
                control(o, s.wanted.get())
            }
        }
        // One that comes while it is stopped waits for it to play.
        Event::Frame => next(o),
        Event::Position(ms) => {
            if o.flag(PLAYING) {
                if o.num(STATUS) == 4. && (o.obj(AUDIO_OUT).is_some() || o.obj(VIDEO_OUT).is_some()) {
                    s.played.set(true);
                    o.set_together(&[(BUFFER, 1.into()), (STATUS, 5.into())]);
                }
                position(o, ms)
            }
        }
        Event::Again(times) => {
            if o.flag(PLAYING) {
                s.repeats.set(s.repeats.get().saturating_add(times as i32));
                position(o, 0)
            }
        }
        Event::End => {
            if o.flag(PLAYING) {
                if o.num(LOOPS) < 0. || s.repeats.get() + 1 < o.num(LOOPS) as i32 {
                    s.repeats.set(s.repeats.get().saturating_add(1));
                    s.loop_on(o);
                    send(o, Command::Seek(0, o.num(RATE)));
                    send(o, Command::Play(true));
                    position(o, 0)
                } else {
                    s.wanted.set(0);
                    show(o, true);
                    if let Some(v) = o.obj(VIDEO_OUT) {
                        video::clear(&v)
                    }
                    position(o, o.num(DURATION) as i64);
                    s.played.set(s.played.get() || o.obj(AUDIO_OUT).is_some() || o.obj(VIDEO_OUT).is_some());
                    o.set_together(&[(PLAYING, false.into()), (STATE, 0.into()), (STATUS, 6.into())]);
                }
            }
        }
        Event::Failed(msg) => {
            s.session.take();
            let url = resolved(o, SOURCE);
            let error = if url.starts_with("http:") || url.starts_with("https:") {
                3
            } else if url::Url::parse(&url).ok().and_then(|u| dux_quick::local_path(&u)).is_some_and(|p| p.exists())
                // AVFoundation's player in Qt doesn't tell the two apart.
                && cfg!(not(target_os = "macos"))
            {
                2
            } else {
                1
            };
            let msg = Value::str(msg);
            let id = s.generation.get();
            o.set_together(&[(PLAYING, false.into()), (STATE, 0.into())]);
            // Who hears of the error finds it here, but the rest as it was. They may also take another source.
            o.set_quiet(ERROR, error);
            o.set_quiet(MESSAGE, msg.clone());
            o.emit(FAILED, &[error.into(), msg]);
            for what in [ERROR, MESSAGE] {
                if id != s.generation.get() || o.is_destroyed() {
                    return;
                }
                o.announce(what)
            }
            unknown(o);
            if id == s.generation.get() && !o.is_destroyed() {
                o.set(STATUS, 7)
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use dux_quick::scene::Scene;
    use session::{Came, Info};
    use std::time::{Duration, Instant};

    const QML: &str = r#"import QtQuick
import QtMultimedia
Item {
    width: 40; height: 40
    property alias player: player
    property alias output: output
    MediaPlayer { id: player; videoOutput: output }
    VideoOutput { id: output; anchors.fill: parent }
}"#;

    /// A player whose pictures come from the test, each as wide as its number.
    struct Playing {
        root: Obj,
        scene: Scene,
        player: Obj,
        output: Obj,
        came: Came,
    }

    impl Playing {
        fn new() -> Self {
            let root = create(QML);
            let scene = Scene::new(root.engine());
            dux_quick::item::set_parent_item(&root, Some(scene.content()));
            let part = |name| match root.get_named(name) {
                Some(Value::Object(o)) => o,
                _ => panic!("no {name}"),
            };
            let (player, output) = (part("player"), part("output"));
            let (session, came) = Session::of_test(&player);
            state(&player).session.replace(Some(session));
            player.set_together(&[(PLAYING, true.into()), (STATE, 1.into()), (STATUS, 5.into())]);
            Self { root, scene, player, output, came }
        }

        /// A process that ends while the first video is made ready crashes in the driver.
        fn end(self) {
            self.root.destroy();
            self.root.engine().shut_down()
        }

        /// They come on another thread, as from a decoder, while nothing is done here.
        fn comes(&self, numbers: std::ops::RangeInclusive<u32>) {
            let came = self.came.clone();
            let send = move || {
                for width in numbers {
                    let p = Pixels { width, height: 1, rgba: vec![0; 4 * width as usize].into() };
                    came.show(Picture::Pixels(p), session::Look::default())
                }
            };
            std::thread::spawn(send).join().unwrap()
        }

        fn shown(&self) -> u32 {
            let Value::Rect(r) = self.output.get_named("sourceRect").unwrap() else { panic!("no size") };
            r.w as u32
        }

        /// What each of so many frames shows.
        fn frames(&self, n: usize) -> Vec<u32> {
            let frame = |_| {
                self.root.engine().poll();
                self.scene.frame(Instant::now());
                self.shown()
            };
            (0..n).map(frame).collect()
        }
    }

    #[test]
    fn pictures_that_came_late_are_seen_one_after_the_other() {
        let p = Playing::new();
        p.comes(1..=1);
        assert_eq!(p.frames(2), [1, 1]);
        // As many as a loop that stands still for 130 ms misses.
        p.comes(2..=5);
        assert_eq!(p.frames(5), [2, 3, 4, 5, 5]);
        // After longer the first ones are too old.
        p.comes(6..=17);
        assert_eq!(p.frames(5), [14, 15, 16, 17, 17]);
        assert!(!p.scene.is_dirty(), "nothing goes on once all are shown");
        p.end()
    }

    /// How many pictures each frame is behind the sound after four came at once, when `each` come before a frame.
    fn behind(each: impl Fn(u32) -> u32) -> Vec<u32> {
        let p = Playing::new();
        p.comes(1..=4);
        let mut last = 4;
        let frame = |i| {
            if i > 0 && each(i) > 0 {
                p.comes(last + 1..=last + each(i));
                last += each(i)
            }
            last - p.frames(1)[0]
        };
        let all = (0..16).map(frame).collect();
        p.end();
        all
    }

    #[test]
    fn pictures_are_soon_with_the_sound_again() {
        // 30 a second at 60 Hz: none is left out.
        assert_eq!(behind(|i| i % 2)[..8], [3, 3, 2, 2, 1, 1, 0, 0]);
        // As many as frames: the screen can't catch up.
        assert_eq!(behind(|_| 1)[..5], [3, 3, 3, 0, 0]);
        // Too many for the screen all the time.
        let slow = behind(|_| 2);
        assert!(slow.iter().sum::<u32>() <= 2 * slow.len() as u32 && slow.contains(&0), "{slow:?}");
    }

    #[test]
    fn nothing_waits_for_an_output_that_is_out_of_sight() {
        let p = Playing::new();
        p.output.set(dux_quick::item::item::VISIBLE, false);
        p.comes(1..=3);
        assert_eq!(p.frames(2), [1, 1]);
        std::thread::sleep(Duration::from_millis(120));
        p.comes(4..=5);
        assert_eq!(p.frames(1), [5]);
        p.end()
    }

    #[test]
    fn a_player_that_gets_its_sound_goes_on_where_it_was() {
        let p = Playing::new();
        let sound = Obj::of(p.root.engine(), &output::AUDIO);
        sound.set(out::MUTED, true);
        p.player.set(AUDIO_OUT, sound.clone());
        p.player.set_together(&[(DURATION, 9000.into()), (SEEKABLE, true.into()), (LOOPS, 2.into()), (RATE, 2.into())]);
        dispatch(&p.player, Event::Again(1));
        dispatch(&p.player, Event::Position(5000));
        state(&p.player).silent.set(true);
        p.player.set_quiet(SOURCE, Value::Url("file:///missing.webm".into()));

        sound.set(out::MUTED, false);
        let info = Info { duration: 9000, audio: 1, video: 1, text: 0, picture: Duration::ZERO };
        dispatch(&p.player, Event::Loaded(info));
        let sent = state(&p.player).session.borrow().as_ref().unwrap().sent.take();
        assert_eq!(sent.last().unwrap(), "seek 5000 at 2", "{sent:?}");
        assert_eq!(sent.iter().rfind(|c| c.starts_with("loops")).unwrap(), "loops 0", "{sent:?}");
        p.end()
    }

    #[test]
    fn the_end_shows_the_last_picture() {
        let p = Playing::new();
        p.output.set(video::video::POLICY, 1);
        p.comes(1..=4);
        dispatch(&p.player, Event::End);
        assert_eq!(p.shown(), 4);
        assert_eq!(p.frames(2), [4, 4]);
        p.end()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_picture_is_kept_only_while_an_output_shows_it() {
        #[derive(Default)]
        struct Screen(Cell<u32>);
        impl dux_scene::VideoSurface for Screen {
            fn texture(&self) -> u64 {
                5
            }
            fn show(&self, _: Box<dyn std::any::Any>) -> bool {
                true
            }
            fn clear(&self) {
                self.0.set(self.0.get() + 1)
            }
        }
        struct Nothing;
        impl dux_scene::VideoMemory for Nothing {
            fn fill(&self, _: &dux_scene::Planar) -> Option<Box<dyn std::any::Any + Send>> {
                None
            }
        }
        for (policy, cleared, destroyed) in [(0, 1, false), (1, 0, false), (1, 0, true)] {
            let p = Playing::new();
            p.output.set(video::video::POLICY, policy);
            let screen = Rc::new(Screen::default());
            state(&p.player).surface.replace(Some(screen.clone()));
            let shows = |width| {
                let picture = Box::new(());
                let filled = platform::Filled { size: (width, 1), picture, by: std::sync::Arc::new(Nothing) };
                p.came.show(Picture::Filled(filled), session::Look::default());
                assert_eq!(p.frames(1), [width]);
            };
            (7..=8).for_each(shows);
            assert_eq!(screen.0.get(), 0, "one after the other");
            control(&p.player, 0);
            assert_eq!(screen.0.get(), cleared);
            if destroyed {
                p.output.destroy()
            } else {
                p.root.engine().invoke(&p.output, "clearOutput", &[]).unwrap().unwrap();
            }
            assert_eq!(screen.0.get(), 1);
            p.end()
        }
    }
}
