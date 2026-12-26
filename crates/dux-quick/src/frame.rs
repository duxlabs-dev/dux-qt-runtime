//! FrameAnimation reports seconds, unlike the millisecond animation jobs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use crate::clock;
use dux_engine::{Engine, Native, Obj, Slot, Value, class};

class! {
    pub FRAME_ANIMATION "FrameAnimation": dux_engine::builtin::QT_OBJECT, mod frame {
        state: |_| Rc::new(Frame::default());
        props {
            RUNNING "running": Ty::Bool;
            PAUSED "paused": Ty::Bool;
            CURRENT_FRAME "currentFrame": Ty::Int, flag::READONLY;
            FRAME_TIME "frameTime": Ty::Real, flag::READONLY;
            SMOOTH_FRAME_TIME "smoothFrameTime": Ty::Real, flag::READONLY;
            ELAPSED_TIME "elapsedTime": Ty::Real, flag::READONLY;
        }
        signals { TRIGGERED "triggered"; }
        methods {
            "start()" => |o,_| { o.set(frame::RUNNING,true); Ok(Value::Undefined) };
            "stop()" => |o,_| { o.set(frame::RUNNING,false); Ok(Value::Undefined) };
            "pause()" => |o,_| { o.set(frame::PAUSED,true); Ok(Value::Undefined) };
            "resume()" => |o,_| { o.set(frame::PAUSED,false); Ok(Value::Undefined) };
            "restart()" => |o,_| { o.set(frame::RUNNING,false); o.set(frame::RUNNING,true); Ok(Value::Undefined) };
            "reset()" => |o,_| { reset(o); Ok(Value::Undefined) };
        }
    }
}

use frame::*;
#[derive(Default)]
struct Frame {
    subscription: RefCell<Option<clock::Subscription>>,
    last: Cell<Option<Instant>>,
    restarting: Cell<bool>,
}

fn reset(o: &Obj) {
    o.state::<Frame>().unwrap().restarting.set(false);
    o.set_together(&[(CURRENT_FRAME, 0.into()), (ELAPSED_TIME, 0.into())]);
    o.state::<Frame>().unwrap().last.set(Some(clock::now(o.engine())));
}

impl Frame {
    fn sync(&self, o: &Obj) {
        self.subscription.take();
        if !o.flag(RUNNING) || o.flag(PAUSED) {
            return;
        }
        self.last.set(Some(clock::now(o.engine())));
        let weak = o.downgrade();
        let sub = clock::subscribe_seen(o.engine(), move |now| {
            let Some(o) = weak.upgrade() else { return };
            let f = o.state::<Frame>().unwrap();
            let dt = now.saturating_duration_since(f.last.replace(Some(now)).unwrap_or(now)).as_secs_f64();
            let n = if f.restarting.replace(false) { -1. } else { o.num(CURRENT_FRAME) };
            let smooth = if n == 0. { dt } else { o.num(SMOOTH_FRAME_TIME) * 0.9 + dt * 0.1 };
            o.set_together(&[
                (CURRENT_FRAME, (n + 1.).into()),
                (FRAME_TIME, dt.into()),
                (SMOOTH_FRAME_TIME, smooth.into()),
                (ELAPSED_TIME, (o.num(ELAPSED_TIME) + dt).into()),
            ]);
            o.emit(TRIGGERED, &[]);
        });
        self.subscription.replace(Some(sub));
        // Starting a FrameAnimation alone does not dirty any item. Give
        // the shared clock a frame source even before its own window
        // maps. Asking every surface can advance it several times in a
        // turn. The watchdog still covers a hidden or stalled window.
        let scenes = crate::scene::all(o.engine());
        let mut visible = scenes.iter().filter(|s| s.is_visible());
        if let Some(s) = visible.clone().find(|s| s.is_active()).or_else(|| visible.next()) {
            s.client().request_frame();
        }
    }
}
impl Native for Frame {
    fn complete(&self, o: &Obj) {
        self.sync(o);
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if o.is_complete() && matches!(s, RUNNING | PAUSED) {
            if s == RUNNING {
                if o.flag(s) {
                    self.restarting.set(o.num(CURRENT_FRAME) > 0.);
                    o.set(ELAPSED_TIME, 0.);
                } else if o.flag(PAUSED) {
                    o.set(PAUSED, false);
                }
            }
            self.sync(o);
        }
    }
    fn leaving(&self, _: &Obj) {
        self.subscription.take();
    }
}
pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("FrameAnimation", &FRAME_ANIMATION)]);
}

#[test]
fn starting_requests_one_visible_frame_without_mutating_the_scene() {
    use crate::scene::{Client, Scene};

    #[derive(Default)]
    struct Counter(Cell<u32>);
    impl Client for Counter {
        fn request_frame(&self) {
            self.0.set(self.0.get() + 1);
        }
    }

    let animation = crate::fixture::create("import QtQuick\nFrameAnimation {}");
    let e = animation.engine();
    let make = |shown| {
        let s = Scene::new(e);
        s.set_visibility(shown);
        let c = Rc::new(Counter::default());
        s.set_client(c.clone());
        (s, c)
    };
    let (_hidden, hidden) = make(0);
    let (first, a) = make(2);
    let (_second, b) = make(2);
    animation.set(RUNNING, true);
    assert_eq!((hidden.0.get(), a.0.get(), b.0.get()), (0, 1, 0));
    assert_eq!(animation.num(CURRENT_FRAME), 0.);
    first.advance(Instant::now());
    assert_eq!(animation.num(CURRENT_FRAME), 1.);
    animation.set(RUNNING, false);
    animation.destroy();
    e.shut_down();
}
