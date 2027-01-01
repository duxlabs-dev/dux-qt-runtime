// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use std::time::Instant;

class! {
    /// Where a track is, counted from where it was last known to be.
    ///
    /// For a stand-in of a media player in a worker, which is told where a track is when it jumps and not while it
    /// plays. As with `MprisPlayer.position`, reading `position` always gives the current one, and nothing tells of it
    /// while the track just plays. Emit `positionChanged()` to have bindings read it again.
    pub(super) PLAYBACK "PlaybackPosition", mod playback {
        qt: "qs::sandbox::PlaybackPosition";
        state: |_| Rc::new(Playback::default());
        tells: true;
        props {
            // The current position in seconds. Writing it emits `positionSet`.
            POSITION "position": Ty::Real, flag::COMPUTED;
            // If the track plays.
            PLAYING "playing": Ty::Bool;
            // How many seconds of the track pass in one second.
            SPEED "speed": Ty::Real => Def::Num(1.);
            // Where the track ends, in seconds, or 0 if that is not known.
            DURATION "duration": Ty::Real;
        }
        signals {
            // `position` was written.
            SET "positionSet"("position");
        }
        methods {
            // Tells where the track is now. Unlike writing `position`, this doesn't emit `positionSet`.
            "locate" => |o, a| {
                locate(o, arg(a, 0).number());
                Ok(Value::Undefined)
            };
        }
    }
}
use self::playback::*;

struct Playback {
    known: Cell<f64>,
    since: Cell<Instant>,
    playing: Cell<bool>,
    speed: Cell<f64>,
}
impl Default for Playback {
    fn default() -> Self {
        Self {
            known: Cell::default(),
            since: Cell::new(Instant::now()),
            playing: Cell::default(),
            speed: Cell::new(1.),
        }
    }
}
impl Playback {
    fn position(&self, o: &Obj) -> f64 {
        let passed = if self.playing.get() { self.since.get().elapsed().as_secs_f64() * self.speed.get() } else { 0. };
        let position = self.known.get() + passed;
        let end = o.num(DURATION);
        if end > 0. { position.min(end) } else { position }
    }
    /// Counts from here on.
    fn rest(&self, position: f64) {
        self.known.set(position);
        self.since.set(Instant::now());
    }
}
impl Native for Playback {
    fn read(&self, o: &Obj, _: Slot) -> Value {
        self.position(o).into()
    }
    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if slot != POSITION {
            return Some(value);
        }
        let position = value.number();
        locate(o, position);
        if !o.is_ending() {
            o.emit(SET, &[position.into()]);
        }
        None
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if matches!(slot, PLAYING | SPEED) {
            self.rest(self.position(o));
            self.playing.set(o.flag(PLAYING));
            self.speed.set(o.num(SPEED));
        }
    }
    fn announced(&self, o: &Obj, slot: Slot) {
        if matches!(slot, PLAYING | SPEED) && !o.is_ending() {
            o.announce(POSITION);
        }
    }
}
fn locate(o: &Obj, position: f64) {
    if let Some(p) = o.state::<Playback>() {
        p.rest(position);
        o.announce(POSITION);
    }
}

#[test]
fn the_position_goes_on_by_itself_while_the_track_plays() {
    let o = crate::tests::qml(
        r#"import Quickshell.Sandbox
        PlaybackPosition {
            property string heard: ""
            duration: 100
            onPositionSet: p => heard += "set " + p + " "
            onPositionChanged: heard += "changed "
        }"#,
    );
    let heard = || o.get_named("heard").unwrap().text().to_string();
    o.assign(POSITION, 10.into()).unwrap();
    assert_eq!(heard(), "changed set 10 ");
    locate(&o, 20.);
    assert_eq!(heard(), "changed set 10 changed ");
    assert_eq!(o.num(POSITION), 20.);

    let back = |seconds| {
        let p = o.state::<Playback>().unwrap();
        p.since.set(p.since.get() - std::time::Duration::from_secs(seconds));
    };
    back(5);
    assert_eq!(o.num(POSITION), 20., "it is paused");
    o.set(PLAYING, true);
    back(5);
    assert_eq!(o.num(POSITION).floor(), 25.);
    o.set(SPEED, 2);
    back(5);
    assert_eq!(o.num(POSITION).floor(), 35.);
    o.set(PLAYING, false);
    back(5);
    assert_eq!(o.num(POSITION).floor(), 35.);
    o.set(PLAYING, true);
    back(1000);
    assert_eq!(o.num(POSITION), 100., "no further than its end");
}
