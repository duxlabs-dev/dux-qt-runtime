use super::*;
use crate::clock;

class! {
    pub CONTROLLER "AnimationController": QT_OBJECT, mod controller {
        state: |_| Rc::new(Controller::default());
        default: "animation";
        props {
            PROGRESS "progress": Ty::Real;
            ANIMATION "animation": Ty::Object("Animation");
        }
        methods {
            "reload()" => |o,_| { reload(o); Ok(Value::Undefined) };
            "completeToBeginning()" => |o,_| { drive(o,0.); Ok(Value::Undefined) };
            "completeToEnd()" => |o,_| { drive(o,1.); Ok(Value::Undefined) };
        }
    }
}
use self::controller::{ANIMATION, PROGRESS};
#[derive(Default)]
struct Controller {
    job: RefCell<Option<Rc<Job>>>,
    /// The time the job was brought to.
    at: Cell<u32>,
    is_seeking: Cell<bool>,
    again: Cell<bool>,
    timer: RefCell<Option<clock::Subscription>>,
}
fn reload(o: &Obj) {
    let c = o.state::<Controller>().unwrap();
    c.timer.take();
    c.job.replace(o.obj(ANIMATION).map(|a| Rc::new(Job::build(&a, &mut [], None, false).once())));
    c.at.set(0);
    c.seek(o);
}
fn drive(o: &Obj, to: f64) {
    let c = o.state::<Controller>().unwrap();
    let Some(duration) = c.job.borrow().as_ref().map(|j| j.duration()) else { return };
    let from = o.num(PROGRESS);
    if duration == 0 || from == to {
        o.set(PROGRESS, to);
        return;
    }
    let start = clock::now(o.engine());
    let weak = o.downgrade();
    let timer = clock::subscribe(o.engine(), move |now| {
        if let Some(o) = weak.upgrade() {
            let dt = now.saturating_duration_since(start).as_secs_f64() * 1000. / duration as f64;
            let p = (from + dt * (to - from).signum()).clamp(0., 1.);
            if p == to {
                o.state::<Controller>().unwrap().timer.take();
            }
            o.set(PROGRESS, p);
        }
    });
    c.timer.replace(Some(timer));
}
impl Controller {
    /// A script or handler on the way can write `progress` again. That is taken up once this seek is over, but one that
    /// writes another each time has to end somewhere. In Qt the stack is full then.
    fn seek(&self, o: &Obj) {
        if self.is_seeking.replace(true) {
            return self.again.set(true);
        }
        for _ in 0..100 {
            let Some(job) = self.job.borrow().clone() else { break };
            let t = (job.duration() as f64 * o.num(PROGRESS)) as u32;
            job.seek(self.at.replace(t), t);
            if !self.again.take() {
                break;
            }
        }
        self.is_seeking.set(false);
    }
}
impl Native for Controller {
    fn complete(&self, o: &Obj) {
        reload(o)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if o.is_complete() {
            match s {
                PROGRESS => self.seek(o),
                ANIMATION => reload(o),
                _ => {}
            }
        }
    }
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        Some(if s == PROGRESS { v.number().clamp(0., 1.).into() } else { v })
    }
    fn leaving(&self, _: &Obj) {
        self.timer.take();
    }
}
