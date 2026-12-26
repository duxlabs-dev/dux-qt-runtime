use super::*;
use dux_quick::worker;
class! {
    pub EFFECT "SoundEffect":dux_engine::builtin::QT_OBJECT,mod effect{
        state: |_|Rc::new(Effect::default());
        props{
            SOURCE "source":Ty::Url;
            LOOPS "loops":Ty::Int=>Def::Num(1.);
            LEFT "loopsRemaining":Ty::Int,flag::READONLY;
            VOLUME "volume":Ty::Real=>Def::Num(1.);
            MUTED "muted":Ty::Bool;
            PLAYING "playing":Ty::Bool;
            STATUS "status":Ty::Enum("Status"),flag::READONLY;
            DEVICE "audioDevice":Ty::Var;
        }
        methods{
            "play"=>|o,_|{start(o);Ok(Value::Undefined)};
            "stop"=>|o,_|{stop(o);Ok(Value::Undefined)};
        }
        enums{"Loop"{Infinite=-2} "Status"{Null=0,Loading=1,Ready=2,Error=3}}
    }
}
use self::effect::*;
#[derive(Default)]
struct Effect {
    generation: Cell<u64>,
    clip: RefCell<Option<Arc<audio::Clip>>>,
    session: RefCell<Option<Session>>,
}
fn state(o: &Obj) -> &Effect {
    o.state().unwrap()
}
fn gain(o: &Obj) -> f64 {
    if o.flag(MUTED) { 0. } else { o.num(VOLUME).clamp(0., 1.) }
}
fn load(o: &Obj) {
    let s = state(o);
    let id = o.engine().next_id();
    s.generation.set(id);
    s.clip.take();
    if o.string(SOURCE).is_empty() {
        stop(o);
        o.set(STATUS, 0);
        return;
    }
    let url = resolved(o, SOURCE);
    o.set(STATUS, 1);
    let reply = worker::reply(o, move |o, (url, clip): (String, Option<Arc<audio::Clip>>)| {
        if state(o).generation.get() != id {
            return;
        }
        state(o).clip.replace(clip);
        if state(o).clip.borrow().is_some() {
            o.set(STATUS, 2);
            if o.flag(PLAYING) && state(o).session.borrow().is_none() {
                play(o)
            }
        } else {
            o.engine().warn(&Error::new(format!("QSoundEffect: Error decoding source {url}")));
            stop(o);
            o.set(STATUS, 3)
        }
    });
    worker::submit(move || {
        let clip = url::Url::parse(&url).ok().and_then(|u| dux_quick::local_path(&u)).and_then(|p| audio::decode(&p));
        reply((url, clip))
    })
}
fn stop(o: &Obj) {
    state(o).session.take();
    o.set_together(&[(PLAYING, false.into()), (LEFT, 0.into())])
}
fn start(o: &Obj) {
    if !o.flag(PLAYING) {
        o.set(PLAYING, true);
        return;
    }
    o.set(LEFT, o.get(LOOPS));
    play(o)
}
fn play(o: &Obj) {
    let s = state(o);
    let Some(clip) = s.clip.borrow().clone() else { return };
    let session = Session::new(o, String::new(), Some(output::target(o, DEVICE)), Some(clip), Default::default());
    session.send(Command::Volume(gain(o)));
    session.send(Command::Play(true));
    s.session.replace(Some(session));
}
pub fn dispatch(o: &Obj, e: Event) {
    match e {
        Event::End => {
            if o.num(LEFT) == 1. {
                stop(o)
            } else {
                if o.num(LEFT) > 0. {
                    o.set(LEFT, o.num(LEFT) - 1.)
                }
                if o.flag(PLAYING) {
                    play(o)
                }
            }
        }
        Event::Failed(msg) => {
            stop(o);
            o.set(STATUS, 3);
            o.warn(&msg)
        }
        _ => (),
    }
}
impl Native for Effect {
    fn begin(&self, o: &Obj) {
        o.set(DEVICE, output::device(o, None, false))
    }
    fn complete(&self, o: &Obj) {
        load(o);
        if o.flag(PLAYING) {
            start(o)
        }
    }
    fn leaving(&self, _: &Obj) {
        self.session.take();
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == LOOPS {
            if v.number() == 0. {
                return Some(1.into());
            }
            if v.number() < 0. && v.number() != -2. {
                o.engine()
                    .warn(&Error::new("SoundEffect: loops should be SoundEffect.Infinite, 0 or positive integer"));
                return None;
            }
        }
        Some(v)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if !o.is_complete() {
            return;
        }
        match s {
            SOURCE => {
                stop(o);
                load(o)
            }
            PLAYING => {
                if o.flag(s) {
                    start(o)
                } else {
                    stop(o)
                }
            }
            LOOPS if o.flag(PLAYING) => o.set(LEFT, o.get(LOOPS)),
            MUTED | VOLUME => {
                if let Some(session) = self.session.borrow().as_ref() {
                    session.send(Command::Volume(gain(o)))
                }
            }
            DEVICE => {
                if let Some(session) = self.session.borrow().as_ref() {
                    session.send(Command::Device(output::target(o, DEVICE)))
                }
            }
            _ => (),
        }
    }
}
