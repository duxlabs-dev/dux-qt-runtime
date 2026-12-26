// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use std::time::{Duration, Instant};
pub fn register(e: &Engine) {
    e.register("Quickshell", &[], &[("SystemClock", &CLOCK), ("ElapsedTimer", &TIMER)])
}
class! {
    CLOCK "SystemClock", mod clock {
        qt: "SystemClock";
        state: |_| Rc::new(Clock::default());
        props {
            ENABLED "enabled": Ty::Bool => Def::Bool(true);
            PRECISION "precision": Ty::Enum("Enum") => Def::Num(3.);
            DATE "date": Ty::Date, flag::READONLY;
            HOURS "hours": Ty::Int, flag::READONLY;
            MINUTES "minutes": Ty::Int, flag::READONLY;
            SECONDS "seconds": Ty::Int, flag::READONLY;
        }
        enums {
            "Enum" { Hours = 1, Minutes = 2, Seconds = 3 }
        }
    }
}
#[derive(Default)]
struct Clock(Cell<u64>);
impl Native for Clock {
    fn begin(&self, o: &Obj) {
        self.tick(o)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if matches!(s, clock::ENABLED | clock::PRECISION) {
            self.tick(o)
        }
    }
    fn leaving(&self, o: &Obj) {
        o.engine().cancel(self.0.take())
    }
}
impl Clock {
    fn tick(&self, o: &Obj) {
        use self::clock::*;
        o.engine().cancel(self.0.take());
        if !o.flag(ENABLED) {
            return;
        }
        let now = dux_services::qt::time::DateTime::now();
        let t = now.local();
        let step = match o.num(PRECISION) as i32 {
            1 => 3600000,
            2 => 60000,
            _ => 1000,
        };
        o.trace_timer(step as u64);
        let local = ((t.hour as i64 * 60 + t.minute as i64) * 60 + t.second as i64) * 1000 + t.millisecond as i64;
        let rem = local % step;
        let seconds = (local - rem) / 1000;
        let weak = o.downgrade();
        // On the dot: whoever looks at a clock sees when it is late.
        let next = Instant::now() + Duration::from_millis((step - rem) as u64);
        self.0.set(o.engine().at(next, Duration::ZERO, move |_| {
            if let Some(o) = weak.upgrade() {
                o.state::<Clock>().unwrap().tick(&o)
            }
        }));
        o.set_together(&[
            (DATE, Value::Date((now.0 - rem) as f64)),
            (HOURS, (seconds / 3600).into()),
            (MINUTES, (seconds / 60 % 60).into()),
            (SECONDS, (seconds % 60).into()),
        ]);
    }
}
class! {
    TIMER "ElapsedTimer", mod timer {
        qt: "ElapsedTimer";
        state: |_| Rc::new(Timer(Cell::new(Instant::now())));
        methods {
            "elapsed" => |o, _| Ok(elapsed(o, false).as_secs_f64().into());
            "restart" => |o, _| Ok(elapsed(o, true).as_secs_f64().into());
            "elapsedMs" => |o, _| Ok((elapsed(o, false).as_millis() as f64).into());
            "restartMs" => |o, _| Ok((elapsed(o, true).as_millis() as f64).into());
            "elapsedNs" => |o, _| Ok((elapsed(o, false).as_nanos() as f64).into());
            "restartNs" => |o, _| Ok((elapsed(o, true).as_nanos() as f64).into());
        }
    }
}
struct Timer(Cell<Instant>);
impl Native for Timer {}
fn elapsed(o: &Obj, restart: bool) -> Duration {
    let start = &o.state::<Timer>().unwrap().0;
    let now = Instant::now();
    now - if restart { start.replace(now) } else { start.get() }
}
