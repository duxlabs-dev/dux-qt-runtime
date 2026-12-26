//! Video presents its player's frames directly on this surface.
use super::*;
use output::audio as a;
use player::player as p;
class! {
    pub MOVIE "Video":video::OUTPUT,mod movie{
        state: |_|Rc::new(Movie::default());
        props{
            SOURCE "source":Ty::Url;
            AUTO "autoPlay":Ty::Bool;
            LOOPS "loops":Ty::Int=>Def::Num(1.);
            MUTED "muted":Ty::Bool;
            VOLUME "volume":Ty::Real=>Def::Num(1.);
            RATE "playbackRate":Ty::Real=>Def::Num(1.);
            STATE "playbackState":Ty::Int,flag::READONLY;
            STATUS "status":Ty::Int,flag::READONLY;
            DURATION "duration":Ty::Real,flag::READONLY;
            POSITION "position":Ty::Real;
            BUFFER "bufferProgress":Ty::Real,flag::READONLY;
            AUDIO "hasAudio":Ty::Bool,flag::READONLY;
            VIDEO "hasVideo":Ty::Bool,flag::READONLY;
            SEEKABLE "seekable":Ty::Bool,flag::READONLY;
            ERROR "error":Ty::Int,flag::READONLY;
            MESSAGE "errorString":Ty::String,flag::READONLY;
            META "metaData":Ty::Var,flag::READONLY;
        }
        signals{
            PLAY "playing"; PAUSE "paused"; STOP "stopped"; FAILED "errorOccurred"("error","errorString");
        }
        methods{
            "play"=>|o,_|{player::control(&inner(o),1);Ok(Value::Undefined)};
            "pause"=>|o,_|{player::control(&inner(o),2);Ok(Value::Undefined)};
            "stop"=>|o,_|{player::control(&inner(o),0);Ok(Value::Undefined)};
            "seek"=>|o,a|{inner(o).set(p::POSITION,first(a));Ok(Value::Undefined)};
        }
    }
}
use self::movie::*;
#[derive(Default)]
struct Movie {
    player: RefCell<Option<WeakObj>>,
}
fn inner(o: &Obj) -> Obj {
    o.state::<Movie>().unwrap().player.borrow().as_ref().unwrap().upgrade().unwrap()
}
impl Native for Movie {
    fn begin(&self, o: &Obj) {
        let e = o.engine();
        let m = Obj::new(e, e.native_type(&player::PLAYER), None);
        m.set_parent(Some(o));
        self.player.replace(Some(m.downgrade()));
        let output = Obj::of(e, &output::AUDIO);
        output.set_parent(Some(&m));
        m.set(p::AUDIO_OUT, output);
        m.set(p::VIDEO_OUT, o.clone());
        for (src, dst) in [
            (p::STATE, STATE),
            (p::STATUS, STATUS),
            (p::DURATION, DURATION),
            (p::POSITION, POSITION),
            (p::BUFFER, BUFFER),
            (p::AUDIO, AUDIO),
            (p::VIDEO, VIDEO),
            (p::SEEKABLE, SEEKABLE),
            (p::META, META),
            (p::ERROR, ERROR),
            (p::MESSAGE, MESSAGE),
        ] {
            let weak = o.downgrade();
            m.on(SigId::changed(src), move |m, _| {
                if let Some(o) = weak.upgrade() {
                    o.set(dst, m.get(src));
                    if dst == STATE {
                        o.emit(
                            match m.num(src) as i32 {
                                1 => PLAY,
                                2 => PAUSE,
                                _ => STOP,
                            },
                            &[],
                        )
                    }
                }
            });
        }
        let weak = o.downgrade();
        m.on(p::FAILED, move |_, args| {
            if let Some(o) = weak.upgrade() {
                o.emit(FAILED, args)
            }
        });
    }
    fn complete(&self, o: &Obj) {
        inner(o).mark_complete()
    }
    /// What the player and its output make of a value holds here too.
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        let (to, slot) = match s {
            LOOPS => (inner(o), p::LOOPS),
            RATE => (inner(o), p::RATE),
            POSITION => (inner(o), p::POSITION),
            VOLUME => (inner(o).obj(p::AUDIO_OUT)?, a::VOLUME),
            _ => return Some(v),
        };
        // It may be the one this came from, and a position it gets is a seek.
        if to.num(slot) != v.number() {
            to.set(slot, v)
        }
        Some(to.get(slot))
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        match s {
            SOURCE => {
                let url = if o.string(s).is_empty() { String::new() } else { resolved(o, s) };
                inner(o).set(p::SOURCE, Value::Url(url.into()))
            }
            MUTED => inner(o).obj(p::AUDIO_OUT).unwrap().set(a::MUTED, o.get(s)),
            AUTO => inner(o).set(p::AUTO, o.get(s)),
            _ => (),
        }
    }
}
