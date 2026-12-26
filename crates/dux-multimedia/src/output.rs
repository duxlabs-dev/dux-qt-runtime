use super::*;
use dux_quick::worker;
use std::time::Duration;

#[derive(Clone, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub mode: i32,
}
class! {
    pub AUDIO "AudioOutput":dux_engine::builtin::QT_OBJECT,mod audio{
        state: |_|Rc::new(Output);
        props{
            DEVICE "device":Ty::Var;
            VOLUME "volume":Ty::Real=>Def::Num(1.);
            MUTED "muted":Ty::Bool;
        }
        methods{
            "setVolume"=>|o,a|{o.set(audio::VOLUME,first(a));Ok(Value::Undefined)};
            "setMuted"=>|o,a|{o.set(audio::MUTED,first(a));Ok(Value::Undefined)};
            "setDevice"=>|o,a|{o.set(audio::DEVICE,first(a));Ok(Value::Undefined)};
        }
    }
}
struct Output;
impl Native for Output {
    fn begin(&self, o: &Obj) {
        o.set(audio::DEVICE, device(o, None, false))
    }
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        Some(if s == audio::VOLUME { v.number().clamp(0., 1.).into() } else { v })
    }
}
pub fn target(o: &Obj, slot: Slot) -> String {
    if let Value::Js(r) = o.get(slot) {
        let js = o.engine().js();
        if !js.get(&r, "isDefault").truthy()
            && let Value::String(id) = js.get(&r, "id")
        {
            return id.to_string();
        }
    }
    String::new()
}
pub fn device(o: &Obj, d: Option<&Device>, default: bool) -> Value {
    let id = d.map_or("", |d| &d.id);
    o.engine().js().object(&[
        ("id", Value::str(id)),
        ("description", Value::str(d.map_or("", |d| &d.name))),
        ("mode", d.map_or(0, |d| d.mode).into()),
        ("isDefault", default.into()),
        ("isNull", d.is_none().into()),
    ])
}

class! {
    pub DEVICES "MediaDevices":dux_engine::builtin::QT_OBJECT,mod devices{
        state: |_|Rc::new(Devices::default());
        props{
            INPUTS "audioInputs":Ty::Array,flag::READONLY;
            OUTPUTS "audioOutputs":Ty::Array,flag::READONLY;
            CAMERAS "videoInputs":Ty::Array,flag::READONLY;
            INPUT "defaultAudioInput":Ty::Var,flag::READONLY;
            OUTPUT "defaultAudioOutput":Ty::Var,flag::READONLY;
            CAMERA "defaultVideoInput":Ty::Var,flag::READONLY;
        }
    }
}
use devices::*;
#[derive(Default)]
struct Devices {
    timer: Cell<u64>,
    waiter: Cell<u64>,
    last: RefCell<Vec<Device>>,
}
impl Native for Devices {
    fn begin(&self, o: &Obj) {
        for slot in [INPUT, OUTPUT, CAMERA] {
            o.set(slot, device(o, None, false))
        }
    }
    fn complete(&self, o: &Obj) {
        refresh(o)
    }
    fn leaving(&self, o: &Obj) {
        o.engine().cancel(self.timer.take());
        platform::forget(self.waiter.take())
    }
}
fn refresh(o: &Obj) {
    let refresh_in = |o: &Obj, time| {
        let weak = o.downgrade();
        let id = o.engine().after(time, move || {
            if let Some(o) = weak.upgrade() {
                refresh(&o)
            }
        });
        o.state::<Devices>().unwrap().timer.set(id)
    };
    // Asked before the list is made, for no change to fall in between. They come many at a time.
    let changed = worker::reply(o, move |o, ()| {
        o.engine().cancel(o.state::<Devices>().unwrap().timer.take());
        refresh_in(o, Duration::from_millis(200))
    });
    let waiter = platform::when_devices_change(move || changed(()));
    platform::forget(o.state::<Devices>().unwrap().waiter.replace(waiter));
    let reply = worker::reply(o, move |o, (list, told): (Vec<Device>, bool)| {
        let d = o.state::<Devices>().unwrap();
        if *d.last.borrow() != list {
            d.last.replace(list.clone());
            for (mode, all, default) in [(1, INPUTS, INPUT), (2, OUTPUTS, OUTPUT), (3, CAMERAS, CAMERA)] {
                let values: Vec<_> = list
                    .iter()
                    .filter(|v| v.mode == mode)
                    .enumerate()
                    .map(|(i, v)| device(o, Some(v), i == 0))
                    .collect();
                let first = values.first().cloned().unwrap_or_else(|| device(o, None, false));
                o.set_together(&[(all, Value::Array(Rc::new(values))), (default, first)])
            }
        }
        if !told {
            o.engine().cancel(d.timer.take());
            refresh_in(o, Duration::from_secs(5))
        }
    });
    worker::submit(move || reply(platform::devices()))
}
